# Architecture Specification: AArch64 (ARM64)

## Status: PRE-ALPHA / PLANNING

## 1. Device Tree (DTB) vs ACPI
Unlike x86, ARM targets often rely on Device Trees.
* **Strategy:** unaOS for ARM will prioritize **ACPI** (ServerReady/SystemReady compliance) to unify the boot flow with x86.
* **Fallback:** For mobile devices (Pixel, etc.), a "Shim Loader" will translate the proprietary DTB into a standardized ACPI format for the kernel.

## 2. Page Size
* **Target:** 16KB Pages.
* **Reason:** Apple Silicon utilizes 16KB pages for performance. To emulate macOS apps efficiently on M-series chips later, our kernel memory manager must support non-4KB page alignment natively.

## 3. Interrupt Controller (GIC) — v2 / v3 parameterization

The AArch64 interrupt controller is the Arm Generic Interrupt Controller (GIC),
the analogue of the x86 local APIC + I/O APIC. A single driver
(`crates/kernel/src/arch/aarch64/gic.rs`) speaks **both** major GIC
architectures behind one public API; the version is chosen at runtime so the
same kernel image runs on either:

* **GICv2** — the QEMU `virt` board default (`gic-version=2`, a GIC-400-class
  model) and the real Raspberry Pi 4 (BCM2711 GIC-400). Two register banks: the
  global **Distributor (GICD)** and a per-core, memory-mapped **CPU interface
  (GICC)**.
* **GICv3** — QEMU `virt` with `gic-version=3`. The memory-mapped GICC is
  replaced by a **system-register CPU interface** (`ICC_*_EL1`), the banked
  SGI/PPI state moves out of the GICD into a per-core **Redistributor (GICR)**,
  and SPIs are routed by MPIDR affinity (ARE=1). The Jetson Orin Nano
  (Tegra234) also has a GICv3, which is why this path exists — but see
  "Orin metal pending" below.

### Version detection

At `gic::init` the driver reads **`ID_AA64PFR0_EL1.GIC` (bits [27:24])**: `0`
selects the GICv2 (memory-mapped) path, non-zero (`0b0001`/`0b0011`) selects the
GICv3 (system-register) path. This is a system-register probe on purpose — it
cannot fault, and a non-zero field is exactly the capability the v3 path depends
on (the `ICC_*_EL1` registers). We deliberately do **not** probe `GICD_PIDR2`:
its GICv3 offset (`0xFFE8`) lies inside the 64 KiB v3 distributor frame but
**outside** the 4 KiB GICv2 distributor, so an MMIO read there raises an
external abort on a v2 machine (confirmed on QEMU `virt` `gic-version=2`).

The **`pi` build hard-pins v2 at compile time** (the GIC-400 is never a GICv3):
detection and the entire v3 code path are `#[cfg(not(feature = "pi"))]`, so
`is_v3()` folds to a compile-time `false` and the Pi image is byte-identical to
the pre-v3 driver. Every v3 addition is additive and dispatch-gated; the shared
v2 code paths are unchanged.

### Register-model differences (what each public entry point dispatches)

| Operation                | GICv2                              | GICv3                                                        |
|--------------------------|------------------------------------|-------------------------------------------------------------|
| Distributor enable       | `GICD_CTLR` bit0                   | `GICD_CTLR` ARE (bit4) **then** EnableGrp1 (bit1), RWP-waited |
| CPU interface            | `GICC` MMIO (PMR/BPR/CTLR)         | `ICC_SRE_EL1` (+ `ICC_SRE_EL2` at EL2), `ICC_PMR_EL1`, `ICC_CTLR_EL1` (EOImode=0), `ICC_IGRPEN1_EL1` |
| Banked enable (SGI/PPI)  | `GICD_ISENABLER0` / `IGROUPR0`     | per-core Redistributor SGI frame (`GICR_ISENABLER0`, `GICR_IGROUPR0`) |
| Timer PPI 30 enable      | GICD                               | this core's Redistributor                                   |
| SPI routing              | `GICD_ITARGETSR` (CPU bitmask)     | `GICD_IROUTER<n>` (MPIDR affinity)                          |
| Acknowledge / EOI        | `GICC_IAR` / `GICC_EOIR`           | `ICC_IAR1_EL1` / `ICC_EOIR1_EL1`                            |
| Send SGI (IPI)           | `GICD_SGIR`                        | `ICC_SGI1R_EL1`                                             |

On the QEMU `virt`/UEFI path the kernel runs at **EL2** with IRQs routed there
(`HCR_EL2.IMO`); EL2 accesses to the `ICC_*_EL1` **physical** interface are
gated by `ICC_SRE_EL2.SRE`, which the v3 CPU-interface bring-up sets in addition
to `ICC_SRE_EL1`.

### Self-SGI delivery smoke

After the GIC is initialized (both versions, QEMU `virt` path only) the boot
core sends a free SGI (INTID 15) to itself and confirms it is delivered through
the IRQ vector, printing `:: GIC self-SGI delivered (v2) ::` /
`(v3) ::`. It runs before the timer is armed and before IRQs are globally
unmasked, so it briefly unmasks `PSTATE.I` itself, then restores `DAIF`. This is
the boot-core IPI smoke; cross-*core* SGI delivery is proven once the secondaries
are up (see SMP below).

### SMP (multi-core bring-up)

Two release mechanisms, selected by platform:

* **QEMU `virt` / UEFI — PSCI `CPU_ON` (Arc JC2).** UEFI starts only the boot
  core; the other three sit in PSCI-off state. The kernel starts them with the
  standardized **PSCI `CPU_ON`** call (function ID `0xC400_0003`) over the **SMC**
  conduit — the conduit that reaches QEMU's emulated PSCI from an EL2 guest
  (`virt,virtualization=on` advertises `method = "smc"` in the generated `/psci`
  node, confirmed via `qemu-system-aarch64 … -machine …,dumpdtb=…`; an `hvc` from
  EL2 would instead target our own EL2 vector). A woken core comes up through a
  CPU reset — MMU off, caches off, DAIF masked, at **EL2** — so it does not
  inherit the BSP's live registers. Rather than build fresh tables, the BSP
  **captures its live EL2 state** — `MAIR_EL2`/`TCR_EL2`/`TTBR0_EL2`/`SCTLR_EL2`
  plus `CPTR_EL2` (the FP-enable a PSCI-reset core does not inherit) — and each
  secondary **replays** it to join UEFI's identity map
  (`arch/aarch64/smp_virt.rs::enable_mmu_virt`, the EL2 analogue of the baremetal
  `boot::enable_mmu`). It then runs its own per-core GICv3 bring-up
  (`gic::init_secondary_v3` — redistributor wake + the system-register CPU
  interface, both banked) and **parks in WFI with IRQs unmasked**. The arc's
  verdict is cross-core SGI (`ICC_SGI1R_EL1`): BSP → each AP and AP → BSP, logged
  as `:: AARCH64 SMP: AP <n> online ::` plus the `BSP -> AP` / `AP -> BSP` SGI
  lines. GICv3 only, runtime-gated on `gic::is_v3()`; the GICv2 `virt` run stays
  single-core and byte-identical to baseline.
* **Raspberry Pi 4 bare-metal — spin-table (`arch/aarch64/smp.rs`).** The GPU
  firmware parks cores 1-3 in a spin-table; the kernel releases each by writing
  its entry into that core's release slot and `SEV`. Unchanged by JC2 — the whole
  PSCI path is `#[cfg(not(feature = "pi"))]`, so every Pi image compiles it out.

#### Open investigation: core-3 bring-up vs image size (CORE3-SMP)

**Status: ROOT CAUSE FOUND + FIX SHIPPED (QEMU-green; metal 4/4 confirmation pending the
attended bench).** The 2026-07-15 probe bench proved core-3 delivery correct and the id-0
corruption kernel-side; disassembly of the >1 MiB build then pinned the exact mechanism (an
MMU-off stack spill of the core-id argument reloaded stale-cacheable after `enable_mmu`), and
the fix re-derives the id from `MPIDR_EL1` with the MMU on. See **⚡ PROBE VERDICT** and
**✅ FIX** below. The static-analysis narrative that follows is preserved as the record of what
was ruled out — note hypothesis 5 ("`core_raw` is preserved") is the one the probe + codegen
overturned.

**Symptom (attended A-B-A bench, real Pi 4 / BCM2711, 2026-07-14).** With the same
silicon, card, and power supply minutes apart (thermal/environment excluded), the
spin-table release of **core 3** fails **deterministically as a function of `kernel8.img`
size**:

| `kernel8.img` size | hex | cores online |
|---|---|---|
| 524,232 B | `0x7ffc8` | 1, 2, 3 — **4/4** |
| 588,936 / 589,960 B | `0x8fc48` / `0x8fc88` | 1, 2 up; **core 3 timeout** |
| 704,080 B | `0xabdd0` | 1, 2 up; **core 3 timeout** |

Cores 1 and 2 always come up; everything else is healthy on 3 cores. QEMU `raspi4b`
models the same spin-table and brings up **4/4 at every size** — it never reproduces,
so the proof burden here is static analysis, not a repro.

**The tell.** Every failing boot (5 logged, across the `0x8fc88` and `0xabdd0` sizes) is
byte-consistent: cores 1 and 2 log their own ids, then a **phantom `:: AARCH64 SMP:
core 0 online ::`** appears where core 3's line should be, and `CORE_READY[3]` never
sets → the wait loop times out. Since only cores {1,2,3} are released and 1/2 report
correctly, the phantom "core 0" **is** physical core 3: it runs `__secondary_rust(0)`
end-to-end (per-CPU init, GIC, timer, `CORE_READY[0].store`) with `core_raw == 0`.

**The arithmetic — the boundary is exactly 1 MiB.** The GPU firmware loads `kernel8.img`
to `0x80000`; `.bss` is `NOLOAD`, so the image file is exactly the loaded sections and
`img_size == __bss_start - 0x80000`. Image end (`= __bss_start`):

* passing `0x7ffc8`  → `0x80000 + 0x7ffc8 = 0xFFFC8`  (56 B **below** 1 MiB)
* failing `0x8fc48`  → `0x80000 + 0x8fc48 = 0x10FC48` (**above** 1 MiB)

So the loaded image (`.text`/`.rodata`/`.data`) crossing **`0x100000` (1 MiB)** is the
threshold. Note the BCM2711 **L2 cache is exactly 1 MiB** — i.e. the image stops fitting
in L2 at the same point.

**What is ruled out (kernel side):**

1. *No firmware-memory overlap.* The base DTB `/memreserve/` reserves only page 0
   (`0x0..0x1000`); the firmware relocates the **final** DTB high (observed
   `0x2eff2700`) and CMA sits at `0x30000000`. All firmware placements are logged
   **identically in passing and failing boots** — nothing firmware-placed sits at or
   near 1 MiB, and the layout does not move with image size.
2. *Release addresses are correct.* The DTB `cpu-release-addr` values
   (`0xd8/0xe0/0xe8/0xf0` for cores 0-3) match `smp.rs::RELEASE_ADDR`, and all sit in
   page 0 — never overlapped by an image at `0x80000+`.
3. *Mailbox cache-clean is correct and size-invariant.* `clean_range(0xe0, 0x18)`
   covers `0xe0..0xf8`, all within the single 64 B line at `0xc0`, so the one `DC CVAC`
   flushes core 3's slot (`0xf0`) to PoC. The addresses are fixed constants — identical
   at every image size.
4. *Mailbox mapping is identical across sizes.* `0xf0` lies in the L3-paged first 2 MiB
   block (`USER_REGION` keeps `l2_idx == 0` in both builds); page 0 is `ram_page`
   (Normal cacheable, EL1) in both — same attributes regardless of size.
5. *`core_raw` is preserved.* `_secondary_start` reads `MPIDR_EL1` at **EL2** (physical
   affinity) into `x0` and tail-calls `__secondary_rust(x0)`; `drop_to_el1` clobbers
   only `x0` and the compiler spills the argument to a callee-saved register across the
   call. If core 3 entered with `x0 == 3` it would print `3`.

**The paradox that forces the STOP.** The BSP writes one identical entry value to all
three release slots in a uniform loop and flushes them with one size-invariant sequence;
cores 1 and 2 read their affinity correctly at EL2 (where `MPIDR_EL1` cannot read 0 for
core 3). Yet core 3 alone runs as id 0, deterministically, and only once the image
exceeds 1 MiB. Nothing in the kernel path differs per-core for core 3 or per-size for the
mailbox. The divergence therefore lies **below the kernel** — in the BCM2711 GPU-firmware
/ armstub delivery of the last core, or a micro-architectural effect keyed to the 1 MiB =
L2-size boundary (e.g. the branch-target/mailbox line's visibility to a core that fetches
MMU-off / cache-off once the image no longer fits L2). This is not resolvable by static
inspection of `smp.rs`/`boot.rs`, so per the arc's STOP tripwire **no speculative linker
reservation or stack relocation was shipped** — there is no identified structure at the
boundary for a reservation to protect.

**⚡ PROBE VERDICT (attended Pi bench, 2026-07-15 — INVERTS the conclusion above).** The
`core3probe` instrumentation (merged `da47846`; raw PL011 dump as the first instructions of
`_secondary_start`, MMU-off, no stack) captured core 3's record clean on a real BCM2711 boot
where core 3 subsequently failed: **`[03E2X0]` — MPIDR Aff0 = 3, CurrentEL = EL2, arrival
x0 = 0 — on the same boot as the phantom "core 0 online" + "core 3 did not come online"**
(log `~/unaos-bench/core3probe-boot3-2026-07-15.log`; build 712656 B, the >1 MiB regime).
Decision-table row 1: firmware/armstub delivery of core 3 is CORRECT and `MPIDR_EL1` does
NOT read 0. Both surviving below-kernel mechanisms are REFUTED — **the id-0 corruption is
KERNEL-SIDE, after the asm stub**: somewhere in `__secondary_rust`/`drop_to_el1`/the
`core_raw` argument path, a correctly-read id 3 becomes 0, only on ≥1 MiB images. (Probe-idiom
note for any multi-core rerun: the three secondaries write the PL011 DR unarbitrated, so racing
records drop or corrupt — QEMU's modeled FIFO hid this, only one clean record survives per metal
boot; add a UART mutex or MPIDR-staggered delay if a future probe needs all three in one boot.)

**✅ FIX (CORE3-FIX arc, 2026-07-15 — mechanism proven by disassembly, structural fix shipped).**
Disassembling `<__secondary_rust>` from the >1 MiB build
(`llvm-objdump -d target/aarch64-base/release/unaos-kernel`) proved the mechanism the probe
predicted, and overturned hypothesis 5 above. The pre-fix codegen spilled the `core_raw`
argument to the **stack with the MMU off**, then reloaded it **cacheable after `enable_mmu`**:

```
d95e4: stp x30, x0, [sp,#0x10]   ; core_raw (x0) spilled to sp+0x18 — MMU OFF (Device/non-cacheable → DRAM)
d95f0: bl  drop_to_el1
d95f4–d9634: (enable_mmu inlined) ; MMU + D-cache turn ON here
d96b4: add x9, sp, #0x18          ; serial_println! passes &core = pointer to the spill slot
d96d8: ldr x0, [sp,#0x18]         ; RELOAD (cacheable) feeds CORE_READY[core] index + wait_and_run(core)
d96f4: stlrb w19, [x8]            ; CORE_READY[core].store(true), x8 indexed by the reloaded value
```

The MMU-off store writes DRAM directly; the post-`enable_mmu` cacheable reloads can hit a stale
(zero) L2 line for that stack address — the BSP runs cacheable over all RAM and can speculatively
allocate lines in `SECONDARY_STACKS` (which `_start` zeroed). That reproduces the phantom exactly:
percpu/GIC/timer init use a callee-saved copy (`x19` = correct id 3), but the print, `CORE_READY`
index, and `wait_and_run` use the stale-reloaded spill (id 0). It is QEMU-invisible (TCG models no
caches) and image-size-deterministic because stale-line residency in the 1 MiB L2 is layout-dependent.
This is the same mismatched-attributes coherency class as the spin-table slot's `DC CVAC` note.
Hypothesis 5's "compiler spills to a callee-saved register" was half-right — it *also* spills to the
stack, and `serial_println!`'s Display-by-reference forces the pointer-to-slot that keeps the stack
copy load-bearing.

**The fix (`smp.rs::__secondary_rust`):** ignore the incoming argument (now `_advisory`) and
re-derive the id from `MPIDR_EL1` **after** `drop_to_el1()` + `enable_mmu()` (`mrs`, `& 0xff`).
`drop_to_el1` seeds `VMPIDR_EL2` with the real MPIDR, so the EL1 read returns the physical Aff0;
and because the `mrs` and every spill of the derived value now execute with the MMU on, each
store/load pair is cacheable-coherent — the stale-line window is deleted, not patched (no cache
maintenance on the stack, no reliance on registers surviving `drop_to_el1`). The derived id is
bounds-checked (`< NUM_CORES`); on garbage the core parks in a `wfe` loop (the pre-fix failure
mode, never worse) rather than panicking through a possibly-unsound path. Post-fix disassembly
confirms it: `d9634: mrs x8, MPIDR_EL1` sits **after** the `SCTLR_EL1` write (MMU on), the id
spill `d9640: str x8,[sp,#0x18]` and its reload `d96ec: ldr x0,[sp,#0x18]` are both MMU-on, and
the advisory x0 is no longer spilled at all. The asm stubs are unchanged (x0 became advisory);
`smp_virt.rs`/`boot_virt.rs`/`boot_tegra.rs` are out of lane — the analogous virt/Tegra pattern is
flagged upward separately.

**Gate:** `./arroyo check` green both arches; `kernel8` builds clean; `kernel8-test` byte-equivalent
(41 PASS, CAPSTONE 6/6 on APs [1,2,3], K3-mount `[w=0x1ff]` + K4-write `[w=0x7f]` + F2/F3 locked
240000/240000, 0 forbidden); `test-arm` MISSION SUCCESS (virt untouched). QEMU brings up 4/4 at
every size and can never reproduce the regression — the real verdict was always metal.

**✅✅ METAL-CONFIRMED (2026-07-15 attended Pi bench, Peter physical, boot 1 — the verdict).**
A **>1 MiB build (`kernel8.img` 712,464 B loaded to `0x80000` — squarely the failing regime)
brought ALL FOUR cores online**: cores 1/2/3 each logged their own correct id, **no phantom
"core 0"**, no bring-up timeout, all 3 IPIs OK, and **CAPSTONE ran 6/6 COMPLETE** (workers on
cores 2 + 3) — **the first full-core boot in the >1 MiB regime since the regression.** Same boot:
F2/F3 witnesses both `locked 240000/240000 intact` (unlocked lost exactly 50%) under true 4-core
parallelism, K3-mount `[w=0x1ff]`, K4-write `[w=0x7f]`, and **two rider captures** — **K3-revoke
`[w=0x7f]`** (the SYS_FGRANT two-phase durable-first revoke ordering exercised against the REAL
card — previously QEMU-only) and **K5-lockspan `[w=0x3f]`** (revoke/re-persist ns-span + create
gate on silicon). **Zero forbidden lines** (no PANIC/EXCEPTION/CMD13/R1/heal). Caveat, verbatim
from the bench: the boot showed the documented stale-fixture signature (card not re-prepped since
the probe bench's 3 boots) — U9/U10 false-FAIL-looking lines (`sector_changed=false` /
`size_grew=false`) + U10-create/U11/U6-grants `(stale image) — demo skipped`. Documented
signature, NOT regressions (0 forbidden, `cleared=true killed=0`). **The strict line closed the
same day: boot 2 (pristine card, fresh flash of the staged `b9bcf53` image, 718,160 B — still
>1 MiB) = `MBENCH PASS 32/32 required witnesses, 0 forbidden` in a single boot — CAPSTONE 6/6
again (second consecutive full-core >1 MiB boot), the whole created-file family real-PASS
(U9/U10/U10-create/U10-delete/U11+defer/reuse/reap/U6-grants), F2/F3 locked 240000/240000, both
riders re-captured.** Serial: `~/unaos-bench/pi-serial-2026-07-15-core3fix-32of32.log`.
Core-3-down on >1 MiB images is no longer an expected signature.

#### SMP-7 — the P53 "only 2 of 4 cores" report: bring-up audit + per-core evidence

**Trigger (metal, 2026-07-24, P53 on a real Pi 4):** *"smp needs serious work. only procs 2 & 4
running regularly."* That is worse than the previously documented intermittent 3/4 (an AP missing
the spin-table release, usually recovered by a power-cycle) and worse than the CORE3-SMP regression
above, which was metal-confirmed fixed. Null hypothesis, as always: **our code**.

**Audit of the release path (`smp.rs`, `boot.rs::_start`/`drop_to_el1`/`enable_mmu`, `cache.rs`,
`gic.rs`).** Read end-to-end against the P53 build. What was checked and what it showed:

*Refuted / clean (no defect found):*

* **Release slots + cache maintenance.** `RELEASE_ADDR = 0xD8/0xE0/0xE8/0xF0` matches the BCM2711
  DTB `cpu-release-addr`; all four lie in the single 64-byte line at `0xC0`, so the one
  `clean_range(0xE0, 0x18)` + `DSB` before `SEV` genuinely publishes all three slots. Order is
  correct (write → clean → DSB → SEV), and the event register is sticky, so an AP that is not yet
  in `WFE` when the `SEV` lands still wakes on its next `WFE`.
* **Low-RAM overlap.** Nothing the kernel places can land on the spin-table page: the image loads at
  `0x80000` with `__bss_end = 0x21B140` (~2.2 MiB) and `__stack_top = 0x29C000`, and the bare-metal
  heap never starts below `0x0200_0000` (32 MiB): `frames::heap_window` picks the lowest free place from there up,
  after the DTB, its reserves, the VideoCore share and the framebuffer are cut (48 MiB on a board, 256 MiB on
  QEMU raspi4b; LEDGER SR10720, the `[heap]` line). The parked cores execute armstub code in
  page 0 undisturbed, and the P47→P53 growth is nowhere near either boundary.
* **Secondary stack arithmetic.** `_secondary_start` sets `SP = &SECONDARY_STACKS + (Aff0+1)*64 KiB`;
  slot 0 is unused, cores 1-3 take disjoint slots 1-3, core 3's top is the array end. No overlap,
  no off-by-one, and the array is `align(16)` so `SP` stays 16-aligned as AArch64 requires.
* **Per-core GIC init is not a cross-core race.** `enable_banked` does an RMW of `GICD_IGROUPR` on
  the Pi path, which looks like an unsynchronised distributor RMW across four cores — but for
  INTID < 32 `IGROUPR0`/`ISENABLER0`/`IPRIORITYR0-7` are **banked per CPU interface** on GICv2, so
  each core is reading and writing its own copy. Not a defect.
* **The CORE3-SMP hazard is not live in this build.** Disassembling `<__secondary_rust>` from the
  P53 kernel: the id is still re-derived by `mrs x8, MPIDR_EL1` *after* the `SCTLR_EL1` write, and
  nothing stored with the MMU off is reloaded afterwards. The 2026-07-15 fix is intact.

*Confirmed weakness (fixed here) — the MMU-off stack window still exists:*

The AP's prologue runs before `drop_to_el1`/`enable_mmu` and **does** write the stack with the MMU
and caches off: `sub sp,sp,#0x30; str x30,[sp,#0x10]; stp x20,x19,[sp,#0x20]`. Those stores go
straight to DRAM while every later access to the same lines is Normal-cacheable — the exact
mismatched-attributes window that produced the phantom "core 0", and the BSP, which has run
cacheable over all of RAM for the whole boot, can hold stale lines covering `SECONDARY_STACKS` in
the cluster-shared 1 MiB L2. Today no MMU-off spill happens to be reloaded, so this is **latent, not
live** — but that property is pure codegen luck, and codegen shifts every time the image does, which
is precisely the layout-dependence the original regression showed. **Fix (always on, no knob, it is
cache maintenance rather than a behaviour change):** the BSP `clean_invalidate_range`s the whole
256 KiB `SECONDARY_STACKS` array to the PoC immediately before the release, so no stale line for any
AP stack can survive into its MMU-off window. `DC CIVAC` is inner-shareable-broadcast, it runs once
at boot, and the BSP never touches those stacks again.

*Suspect, deliberately NOT changed (read-only until metal says otherwise):*

* **`CPUECTLR_EL1.SMPEN` (A72 bit 6) is never set or checked by us** — we inherit whatever the
  VideoCore firmware/armstub left. On Cortex-A72 SMPEN must be set before caches/MMU are enabled for
  the core to participate in coherency, and a non-coherent AP would hang on its first lock or
  atomic — a plausible shape for "core arrives, never reports". It is not instrumented here because
  the register is IMPDEF: an EL1 read can trap to EL2 (we never program `ACTLR_EL2`), and taking an
  exception on a secondary is the failure being investigated. The sound probe is a read/set in the
  asm stub while still at EL2, no stack involved — proposed, not shipped.
* **Nothing distinguishes "never left the spin-table" from "arrived and died".** That is what the
  telemetry below now settles, and it is the prerequisite for any further fix.

**Telemetry (`smp7`, `UNAOS_SMP7=1`; DEFAULT OFF).** Per AP the kernel records the release-write
timestamp (per core, re-stamped by any retry — a core re-released at +500 ms reports +500 ms, not the
first release's instant), the check-in time and the MPIDR the core derived **for itself**, the
bring-up stage reached (`rust → vectors → percpu → gic → timer → ready`), and any re-release count;
the BSP then prints one detail line per core plus the summary, after bring-up settles and before the
IPI smoke test. Every stamp is taken with the MMU already on — instrumenting the MMU-off window with
cacheable stores would re-open the very hazard being hardened; the pre-MMU window is still the
`core3probe` raw-PL011 stub's job. Knob-off removes every `[smp7]` line and the retry, but **not** the
arc's always-on `DC CIVAC` above — knob-off is byte-identical to the rest of SMP-7, not to the
pre-arc image.

```
[smp7] core 1 released=+0ms checkin=+1ms ready=+6ms mpidr=0x80000001 stage=ready retries=0
[smp7] core 3 released=+312ms checkin=-  ready=-   mpidr=0x0        stage=none  retries=3
[smp7] cores online=0xf missed=0x0 at +12ms core1 ok +6ms; core2 ok +9ms; core3 ok +8ms
```

A missing core now reads directly: `stage=none` = never arrived (release/wake path), any other stage
= arrived and died at that step, and the derived `mpidr` catches an id-confusion recurrence. The
summary line is a **snapshot, not a verdict** — an AP can publish `CORE_READY` just after it prints
and then be IPI'd and scheduled by the following lines — so it carries the `at +Nms` instant its
masks describe, and those masks are read as late as possible before the line is formatted.

**Known residual (pre-existing, NOT closed by this arc).** An AP arriving with `MPIDR_EL1 & 0xff >= 4`
computes `SP` past the end of `SECONDARY_STACKS` in `_secondary_start` and writes its MMU-off
prologue there, before `__secondary_rust`'s bounds check can park it — the new stack maintenance
covers only the four legitimate slots, so it does not harden that case. It cannot arise on a
four-core BCM2711 with correct affinity delivery, which is why it stays a noted residual rather than
an arc item; hardening it means bounds-checking Aff0 in the asm stub (no stack, EL2, before the first
store) and parking out-of-range cores there.

**Retry (`smp7_retry`, `UNAOS_SMP7_RETRY=1`; DEFAULT OFF, implies `smp7`).** For an AP that has
**not checked in at all** after its first wait, re-issue the identical write + `DC CVAC` + `DSB` +
`SEV`, up to 3× at ~100 ms. Never applied to a core that arrived and then stopped — that core has
already left the spin-table and re-releasing it would be actively wrong. It is as much an instrument
as a recovery: a core that a re-release recovers indicts the release/wake path; one that never
recovers is losing itself after arrival, and `stage` says where.

**Gates:** `./arroyo check` green both arches; `./arroyo kernel8` builds clean; `kernel8-test 45`
**46/46 required witnesses, 0 forbidden** both knob-off and with `UNAOS_SMP7_RETRY=1`, CAPSTONE 6/6,
and QEMU raspi4b still brings up 4/4 (`online=0xf missed=0x0`). QEMU has never reproduced any of
this — the verdict is metal, on the next attended Pi sitting, with `UNAOS_SMP7=1` (observation) or
`UNAOS_SMP7_RETRY=1` (observation + recovery experiment).
#### SMP-8 — CPUECTLR_EL1.SMPEN: required A72 configuration we never set, and its witness

**Where this comes from.** The SMP-7 audit refuted the release path (slot addresses, the single-line
`DC CVAC`, `DSB`-before-`SEV` ordering, low-RAM overlap, secondary-stack arithmetic, the GICv2
`IGROUPR` "race") and hardened the MMU-off stack window, but named one lead it deliberately did not
ship: **`CPUECTLR_EL1.SMPEN` (Cortex-A72 IMPDEF, bit 6) is never set or checked by us.** SMP-8 both
sets it and instruments it.

**Why it is required configuration, not a workaround.** The A72 TRM makes SMPEN mandatory for any
code that owns a core: it must be set *before* the caches or the MMU are enabled, and while it is
clear the core does not participate in cluster coherency — its lines are not snooped and its
exclusive monitor does not work across the cluster, so the **first `ldaxr`/`stlxr` pair it executes
can spin forever**. Every Linux boot/PSCI stub sets it for exactly this reason. A core handed to us
with SMPEN clear therefore *arrives and never reports* — precisely the P53 shape ("only procs 2 & 4
running regularly"). The set is consequently **always on, no knob**: it weakens nothing and it is
what the hardware documentation requires. Only the *witness* is gated (default-quiet).

**Where the probe lives, and why: `drop_to_el1`, at EL2, before the `eret`** (`arch/aarch64/boot.rs`).
Three reasons, all load-bearing:

* **EL2, not EL1.** `CPUECTLR_EL1` is IMPLEMENTATION DEFINED and an EL1 access can be trapped to EL2
  by `ACTLR_EL2`, which we never program (it resets UNKNOWN). Taking an unexpected exception on a
  secondary is the very failure under investigation, so the access must happen where it cannot trap.
  One residual dependency remains and is worth naming: an EL2 access to `CPUECTLR_EL1` still requires
  that EL3 has not trapped it, i.e. that the armstub left the IMPDEF-register grant in `ACTLR_EL3`
  open — the standard convention for a stub that hands the machine to an OS at EL2, but not something
  QEMU can verify (it models neither the register nor the trap). If the grant were absent the very
  first core would take an EL3 exception in `drop_to_el1` at power-on, before serial is up: the
  failure is deterministic and fail-fast, so **read a totally silent boot with no serial output at all
  as this**, not as an SMP symptom.
* **One insertion covers all four cores.** The BSP reaches `drop_to_el1` from `__rust_boot`; every AP
  reaches it from `__secondary_rust`. Identical code, identical point in each core's life.
* **MMU and caches still off**, which is where the TRM wants the bit set.

The probe is spliced in via a `#[cfg(feature = "pi")]` macro that expands to nothing otherwise. Note
what that cfg is and is not about: `boot::drop_to_el1` is the **Pi/A72** drop and is called only by
`__rust_boot` and `__secondary_rust` — `virt` uses `boot_virt::drop_to_el1`, the Jetson uses
`boot_tegra::drop_to_el1`. But `mod boot` is declared unconditionally in `arch/aarch64/mod.rs`, so
this asm is *assembled into* `virt` and `tegra` images even though nothing there calls it, and
`CPUECTLR_EL1` is IMPDEF with a per-core encoding (`S3_0_C15_C1_4` on the A78AE, not the A72's
`S3_1_C15_C2_1`). The cfg keeps an A72-specific encoding out of every non-A72 image; it is about what
gets assembled, not about who calls it.

**Register and index discipline.** The probe uses **x1–x5 only**; x0 (the stub's own scratch) and x30
(the `eret` target) are untouched, and `drop_to_el1` is a no-argument `extern "C"` fn so x1–x5 are
dead on entry. The Aff0 mask admits 0–255 while the record is 4 slots, so the index is **bounds-checked
before it indexes anything** (`cmp x1,#4 / b.hs`) rather than resting on the platform fact that the Pi
4 is one cluster of four — an out-of-range core skips the *record* only and still gets SMPEN set, which
must never be conditional. Both verified in the disassembly of the shipped `kernel8` image.

**Recording the pre-fix value across the MMU-off boundary.** Each core stores its **raw, pre-fix**
`CPUECTLR_EL1` into `boot::SMP8_CPUECTLR[Aff0]`, plus a magic word into `[4 + Aff0]` — because a
genuinely all-zero reading (SMPEN clear, everything else clear) is the single most interesting result
and must not be indistinguishable from an untouched BSS slot. These stores are MMU-off and
DRAM-direct while every later read is Normal-cacheable, the mismatched-attributes hazard of
§CORE3-SMP. Two properties make the read sound: the object is **exactly one dedicated 64-byte cache
line** (aligned, nothing else ever shares it, so invalidating it can discard nothing), and the reader
clean+invalidates that line to the PoC before loading it.

**The witness (feature `smp8`, `UNAOS_SMP8=1`; DEFAULT OFF).** After bring-up settles,
`smp::report_smp8` prints one line per core plus a verdict:

```
[smp8] core N cpuectlr(pre-fix)=0x… smpen=0|1
[smp8] core N raw=- (not recorded — never reached drop_to_el1)
[smp8] verdict: SMPEN was CLEAR on cores <mask> (recorded <mask>) — …
[smp8] verdict: SMPEN was ALREADY SET on every core recorded (<mask>) — … REFUTED …
[smp8] verdict: every core read 0x0 INCLUDING the BSP … RAZ/WI here …
```

**Core 0 is the control.** The BSP has been taking locks and running atomics for the whole boot, so
it *is* coherent; a reading of `smpen=0` on core 0 cannot be true of the hardware and brands the
whole set as a model artefact. That is what QEMU produces (below). Only when core 0 reads back a
plausible value do the AP readings carry evidence — and then `pre-clear=<mask>` answers the P53
question directly: any AP with SMPEN clear is the smoking gun for 2/4, and the always-on set is the
fix; every core already set refutes the lead and sends the search elsewhere.

**Gates.** `./arroyo check` green both arches; `./arroyo kernel8` clean; `kernel8-test 45` **0
forbidden, CAPSTONE 6/6, 4/4 cores online** both knob-off and with `UNAOS_SMP8=1` — the always-on
SMPEN set does not regress QEMU bring-up. **QEMU raspi4b does not model this IMPDEF register:** all
four cores read `0x0` (RAZ/WI), the write is silently dropped, and the reporter says so rather than
claiming firmware left the cores non-coherent. The whole probe path is nonetheless exercised there —
all four magic words land, so the MMU-off record + invalidating read are proven end-to-end. **The
reading itself is metal-only**, on the next attended Pi sitting with `UNAOS_SMP8=1`.

**Scheduler on the `virt` path — the boot core, since JC3.** The aarch64 scheduler
was `#[cfg(feature = "baremetal")]`-gated and coupled to EL1 (`ELR_EL1`/`SPSR_EL1`
eret paths), while the `virt` kernel runs at EL2. **Arc JC3** un-gates it: after the
JC2 SMP proof completes, the boot core drops **EL2 → EL1** (`arch/aarch64/boot_virt.rs`,
the `virt` analogue of the Pi `boot::drop_to_el1`/`enable_mmu`) and runs the full
6-primitive M4 CAPSTONE there — see the **JC3 result** section below. Only the boot
core drops; the JC2 secondaries stay parked at EL2 and still receive SGIs but run no
scheduled work (SMP scheduling on `virt` remains a later step). The per-core
generic-timer tick is likewise still deferred: arming it on a secondary would
double-count the shared `ticks()` clock the xHCI/e1000 timeout budgets read.

### Fixed-priority multilevel run queues + anti-starvation aging (AARCH64-PRIO)

The run queue is no longer flat round-robin. Each CPU's `RUN_QUEUES` entry is a
`RunQueue` of `NUM_PRIORITIES = 4` FIFO levels (`PRIO_LOW`=0, `PRIO_NORMAL`=1,
`PRIO_HIGH`=2, `PRIO_RT`=3). A dispatch always pops the front of the **highest
non-empty** level (strict priority; round-robin within a level). This ports the
proven x86 design (`arch/x86_64/sched.rs`) to this module's own structures.

- **Spawn API.** `spawn`/`spawn_user`/`spawn_joinable` are unchanged and land every
  task at the default `PRIO_NORMAL` — a single level, so those (many) call sites stay
  behaviourally identical to the pre-priority flat round-robin. A new
  `spawn_prio(name, entry, arg, cpu, priority)` picks a level explicitly.
- **Aging (anti-starvation).** A ready task carries a lock-protected, owning-CPU-only
  `wait_ticks`. `RunQueue::push` (ENQUEUE) re-bases a task to its base-priority level
  and zeroes the clock; a periodic sweep (`RunQueue::age`, run under the same run-queue
  lock as the pop, HIGH→LOW so a promotion is visited at most once) RELOCATES any task
  that has waited `AGE_TICKS` one level UP via a raw `VecDeque` move — its base
  `priority` is untouched, so a promoted-then-dispatched task re-bases on its next
  enqueue. A low task under continuous higher-priority load thus climbs to parity, runs,
  and drops back — starvation is bounded to ~`AGE_TICKS` per level climbed.
- **Aging clock = dispatch passes, not timer ticks (the aarch64 adaptation).** x86 ages
  in its always-live LVT `percpu.ticks`. The aarch64 *cooperative* dispatch paths (the
  BSP demo, the `virt` secondaries, the `virt` CAPSTONE driver, and QEMU raspi4b) have
  **no live periodic tick** — QEMU delivers no Group-1 timer IRQ, so `percpu.ticks` is
  frozen at 0. So aging advances one unit per `dispatch_next` pass on the owning CPU
  (`SchedCpu::age_passes` / `age_last_sweep`), which ticks on *every* path (cooperative
  and preemptive, QEMU and metal). A pass **is** the starvation measure — it counts each
  time the core dispatched someone else while a waiter sat.
- **Contract preservation.** The per-CPU run-queue spinlock ownership, the CPU pulse
  telemetry (`CPU_BUSY`/`CPU_IDLE`, still bumped only on real dispatch/idle in
  `dispatch_next`), and the `virt` busy/idle-heartbeat witness are unchanged: the
  secondary probe tasks are all `PRIO_NORMAL`, so the busy count stays `busy=8`. The
  aging relocate's `push_back` may allocate under the run-queue lock; that is benign
  exactly as at `spawn` — the heap lock is always innermost (run-queue → heap, never
  inverted).

**M3 witness (`priority_aging_witness`).** A self-checking, bounded cooperative pass run
on the `virt` GICv3 boot core (inside `run_capstone_boot_core`, before the CAPSTONE):
`PRIO_HIGH` loaders keep the top level continuously non-empty while one `PRIO_LOW`
candidate must be aged up to run. It asserts the low task completed **while high load was
still active** (only possible via aging) and prints
`:: AARCH64 SCHED: priority+aging PASS ::`. It never hangs — every task does finite work
and the low task never yields, so a broken aging path FAILs loudly instead of wedging the
core. Captured by `UNAOS_GICV3=1 ./arroyo test-arm 40`.

**PRIO-MIX witness (`prio_mix_witness`).** The dedicated priority-mix stress witness the
AARCH64-PRIO landing deferred (the Pi metal ledger recorded it as "mix witness deferred").
Under a genuine mixed-priority load it proves **both** halves of the multilevel scheduler on
one core, back to back, and reports each independently on one line:

- **strict** — from a *drained* queue seeded with `PM_STRICT_HIGH`=3 `PRIO_HIGH` short tasks
  (each runs to completion in one dispatch, no yield) + 1 `PRIO_LOW` short task, a monotonic
  completion-order counter proves the whole high level finished before the low task (its
  finish index is last). This is an **ordering** claim — valid only on a cooperative drained
  start, which is how the witness always runs (both call sites run it before preemption is
  enabled), so it is deliberately *not* asserted under preemption.
- **aged-rescue** — from a drained queue seeded with `PM_AGE_HIGH`=2 `PRIO_HIGH` loaders that
  each yield 40 times (keeping the top level continuously ready) + 1 `PRIO_LOW` no-yield
  canary, the canary is rescued by aging and completes **while high load is still active** —
  the anti-starvation proof. This is a **bounded-rescue** claim (completion before the finite
  load drains), *not* an ordering claim, so it stays honest under real preemption on Pi metal:
  the aging clock is dispatch passes (`SchedCpu::age_passes`), which advance on cooperative and
  preemptive dispatch alike, so a rescued-before-drain low is bounded in either regime.

It emits `:: AARCH64 SCHED: prio-mix witness (strict=..., aged-rescue=...) => PASS/FAIL ::`.
Bounded and never hangs a battery — every task does finite work and neither low task yields,
so `run_until_empty` always drains and a broken scheduler FAILs loudly. It is wired into
**both** witness paths: alongside `priority_aging_witness` on the `virt` GICv3 boot core
(`run_capstone_boot_core`, captured by `UNAOS_GICV3=1 ./arroyo test-arm 40`) and into the Pi
`kernel8` battery (end of `demo_cooperative`, before `start_aps` enables preemption — the
deferred Pi accrual, captured by `./arroyo kernel8-test 35`). On the `virt`/Orin paths the
boot core diverges into `run_capstone_boot_core` before reaching `demo_cooperative`, so each
platform runs the witness exactly once.

### Build knob

`UNAOS_GICV3=1 ./arroyo {arm,test-arm}` appends `-machine gic-version=3` to the
aarch64 `virt` QEMU invocation (QEMU takes the last value of the repeated
machine property). Default stays GICv2. The knob only affects the `virt` runs;
the Pi bare-metal paths (`kernel8*`, QEMU `raspi4b`) are always GICv2.

### Orin metal status

The boot-core GICv3 + generic timer are **METAL-CONFIRMED** on Orin (JM3 MMU + JM4
GIC/timer). **SMP** (all secondaries via PSCI `CPU_ON` + cross-core SGI) is written and
**QEMU-green** (Arc JM5: real Redistributor-frame enumeration for the fused core set,
multi-cluster affinity targeting `Aff2=cluster`/`Aff1=core`/`Aff0=0`, `HCR_EL2`/`CPTR_EL2`
carried in the AP entry stub, SMC conduit), but its **metal boot is ⛔ blocked**: on the real
Orin, PSCI **`CPU_ON` triggers a fatal Tegra RAS Uncorrectable Error** (CBB fabric "Error
response from slave") before any AP comes online, reproducibly across two attended attempts —
while the GICR enumeration, VLPIS stride, and the PSCI *query* path (`AFFINITY_INFO`) all work
on silicon. This is a Tegra-firmware (BL31/MCE) core-bring-up issue, not a JM5 code bug; it
needs a dedicated investigation (see the "JM5 result" section for the syndrome, the sharp
query-works/power-faults split, and the ranked hypotheses). QEMU models no Tegra machine, so
QEMU-green did not — and here could not — imply Orin-correct.

**Scheduler on Orin — the boot core, JM6 (⛔ metal FAILED) → JM6b (fixed; ✅ METAL-CONFIRMED
2026-07-06).** JM6 drops the Orin boot core **EL2 → EL1** (`arch/aarch64/boot_tegra.rs`) to run
the scheduler + CAPSTONE at EL1 — single-core, sidestepping the JM5 `CPU_ON` wall. The original arc
reused JM3's live EL2 identity `L1` as the EL1 table and **dark-hung at the drop on the real Orin**
(5 attended boots): EL2 leaf descriptors set AP[1] (RES1 at EL2), which the EL1&0 regime reads as
"EL0-writable", and the VMSA **forces PXN=1 on any EL0-writable region** — every RAM GiB was
privileged-execute-never, so the first EL1 fetch aborted and the armed `VBAR_EL1` vector could not even
fetch its handler. JM6b fixes it by building an **EL1-precise twin table** (`mmu_tegra`'s `L1_EL1`, RAM
AP[2:1]=0b00) and pointing `TTBR0_EL1` at that. **Metal-confirmed on the first attended boot: EL1
landing line + CAPSTONE 6/6 — the scheduler runs on Orin silicon.** Full story + the confirming
register/descriptor dump in the **JM6 result** section below.

### JC3 result — virt EL2 → EL1 drop + scheduler/CAPSTONE at EL1 (**QEMU-green**)

The `virt` boot core now runs the scheduler and the full six-primitive CAPSTONE at
**EL1**. The whole arc is QEMU-testable (the point is to prove the scheduler/EL1 path
on `virt gic-version=3`); a metal boot is a bonus, not the verdict.

**The drop (`arch/aarch64/boot_virt.rs`).** UEFI hands the `virt` kernel off at **EL2
with the MMU already on**. To run the EL1-coupled scheduler, the boot core builds a
fresh **EL1&0 identity map** — `L1[0]` = the low-1-GiB Device window (GICv3
`0x0800_0000`, PL011 `0x0900_0000`), each firmware-declared RAM GiB = a Normal-WB block
(QEMU `virt` = 1 GiB at `0x4000_0000`), plus a belt-and-braces re-mark of the executing
and stack GiBs — then **arms the EL1 regime with `M=1` while still at EL2** (dormant
there; `SCTLR_EL2` governs EL2 translation). The regime becomes live the instant the
`eret` lands at EL1, so **EL1 never runs a single instruction with its MMU off** — no
atomic ever executes on Device-typed memory (the hazard the Pi drop avoids by running no
atomics in its MMU-off window). `TCR_EL1`/`MAIR`/`SCTLR_EL1` are the proven `boot.rs`
EL1&0 recipe (`SCTLR_EL1` absolute with the A72 RES1 mask, since UEFI never initialised
it). The drop proper mirrors `boot::drop_to_el1` (HCR_EL2.RW, CPTR/CPACR FP-enable,
CNTHCTL, `VMPIDR`/`VPIDR` seed, `SPSR_EL2 = 0x3c5` = EL1h + DAIF masked, `eret` to `x30`),
with one `virt`-specific addition: it **disables the physical timer** (`CNTP_CTL_EL0 = 0`).

**Why the timer is disabled + cooperative CAPSTONE.** The shared IRQ vector stub
`exceptions::__vec_irq` banks `ELR_EL2`/`SPSR_EL2` on the not-baremetal build (compile-time
`irq_el!() == "2"`), which would fault if an IRQ were taken at EL1. So CAPSTONE on `virt`
runs **cooperatively** — exactly how the Pi CAPSTONE already runs under QEMU raspi4b (no
Group-1 delivery; every block/wake carried by the dispatch loop) — and the only periodic
IRQ source is killed before the drop. The JC2 SMP SGIs are quiescent by then (their proof
completed). `SCHED_ACTIVE` stays false.

**Per-CPU EL flip (`arch/aarch64/percpu.rs`).** Baremetal keeps a fixed `TPIDR_EL1`
(compile-time). The not-baremetal build (`virt` + tegra) now selects the thread-pointer
register at **runtime from `CurrentEL`** (`EL2 → TPIDR_EL2`, else `TPIDR_EL1`): the boot
core uses `TPIDR_EL2` for the EL2 bring-up + JC2 SMP proof, then `percpu::init(0)` is
re-called after the drop to seed `TPIDR_EL1`. tegra (always EL2) is behaviour-identical;
Pi is byte-identical (proven).

**Scheduler un-gate (`sched.rs` + `mod.rs`).** The scheduler module is now compiled for
`virt` too; all EL0/user machinery (`spawn_user*`, the user trampoline, the `exit()` slot
teardown, `poke_cpu`'s SGI id) stays `#[cfg(feature = "baremetal")]` (it reaches into the
Pi-only `super::boot`). CAPSTONE runs on the boot core **alone**
(`sched::run_capstone_boot_core`): coordinator and both "worker" cores are the boot core
(`CAP_CORES = [0, 0]`), so every cross-core wake degrades to a same-core cooperative
reschedule. This exercises the *semantics* of all six primitives (a real park + switch +
wake for each); true cross-core contention timing remains the Pi/metal proof.

**Evidence** (`UNAOS_GICV3=1 ./arroyo test-arm 45`):

```
:: AARCH64 SMP: 3/3 secondaries online via PSCI CPU_ON on the GICv3 path ::
:: JC3: SMP proof done; dropping the virt boot core EL2 -> EL1 for the scheduler + CAPSTONE ::
:: AARCH64 exception vectors installed (VBAR_EL1 = 0x7c38c000) ::      <- boot core now at EL1
:: AARCH64 SCHED (virt): boot core 0 at EL1 — running the full M4 CAPSTONE cooperatively ::
:: CAPSTONE Semaphore: PASS ::   :: CAPSTONE Mutex: PASS ::   :: CAPSTONE Channel: PASS ::
:: CAPSTONE Condvar: PASS ::     :: CAPSTONE RwLock: PASS ::  :: CAPSTONE join: PASS ::
:: CAPSTONE COMPLETE — all 6 sync primitives verified in one boot ::
```

The `VBAR_EL1` line (vs the pre-drop `VBAR_EL2`) is the crisp proof the boot core reached
EL1; CAPSTONE 6/6 then runs the scheduler + every sync primitive there. The **JC2 SMP proof
still passes 3/3** (it runs before the drop).

**Regression bar (all held).** `./arroyo check` both arches; `UNAOS_TEGRA=1 ./arroyo build`
both legs + `esp-jetson` link. GICv2 `virt` (`test-arm 25`): behaviour identical — the only
diff is **3 layout-only lines** (kernel ELF `192 → 198` pages, load address, `VBAR_EL2`, all
shifted by the added code). x86 (`test 25`): unaffected (MISSION SUCCESS + U1a/U1b/U2/U3
PASS). Pi (`kernel8-test 30`): **byte-identical mod interleave** (sorted-diff `0` vs a base
worktree at `31ff7a1`, over a log that runs the full Pi scheduler + CAPSTONE + M6g/EL0).

**Deferred (follow-on).** EL0 on `virt` (a `hello`-class program at EL1&0) is still later; the
Orin boot-core drop named here is now done — see the **JM6 result** below. SMP scheduling on
`virt` (dropping the APs too) is likewise later.

### JM6 result — Orin EL2 → EL1 drop + scheduler/CAPSTONE at EL1 (⛔ metal FAILED → **JM6b: fixed + ✅ METAL-CONFIRMED 2026-07-06**)

JM6 repeats the JC3 drop on the **Orin** (Tegra234, Cortex-A78AE) boot core: it drops
**EL2 → EL1** and runs the full six-primitive M4 CAPSTONE cooperatively at EL1 — the first time
the scheduler runs on Orin silicon. Single-core, so it needs no SMP and sidesteps the parked
JM5 `CPU_ON` wall entirely. The Orin path is **not** emulated in QEMU (QEMU models no Tegra
machine), so this lands **QEMU-green** — it compiles under `UNAOS_TEGRA` and the drop MECHANISM
is the JC3 one already proven on `virt` — and its **true verdict is a Peter-attended Orin serial
capture** (metal PENDING).

**The drop (`arch/aarch64/boot_tegra.rs`).** The tegra analogue of `boot_virt.rs`. As originally
landed, JM6 **reused the identity `L1` `mmu_tegra::init` already built** for the EL2 regime as the
EL1 table — the root cause of the metal FAIL (below). Since JM6b, `mmu_tegra::init` builds an
**EL1-precise twin** alongside the live EL2 table (`L1_EL1`, PA = `MmuInfo::ttbr0_el1`): the same
512-entry / RAM-GiB-mask identity shape, but with the EL1&0 leaf recipe — RAM AP[2:1]=`0b00`
(EL1 read-write, no EL0, EL1-executable), Device UXN|PXN — and cleans it to PoC next to the live
one. The EL1 arm points `TTBR0_EL1`/`TCR_EL1`/`MAIR_EL1`/`SCTLR_EL1` at the twin and arms it with
**`SCTLR_EL1.M=1` while still at EL2** (dormant there); it becomes live the instant the `eret`
lands at EL1, so **EL1 never runs a single instruction with its MMU off**. The map is identity,
so PC/SP do not move across the drop. `MAIR_EL1 = 0x04FF` matches the `L1`'s AttrIdx encoding
(Normal-WB / Device-**nGnRE** — Tegra's early-write-ack type, not the Pi/virt nGnRnE). The drop proper
mirrors `drop_el2_to_el1_virt` (VMPIDR/VPIDR seed, CPTR/CPACR FP-enable, CNTHCTL, HCR_EL2.RW,
`SPSR_EL2 = 0x3c5` = EL1h + DAIF masked, `eret` to `x30`, **CNTP disabled**), with one
tegra-specific addition: it **masks DAIF (`daifset #0xf`) up front**, because JM4 leaves IRQs
unmasked at EL2 (it proved the timer PPI delivering there) — CAPSTONE at EL1 needs none, and an
IRQ taken at EL1 would fault the EL2-banking `__vec_irq` stub. `SCTLR_EL1` is the absolute A72
RES1-mask value (`0x30D0_0800 | M|C|I`): every bit in that mask is, on A78AE, still RES1 or a
control whose 1-value is benign for a kernel-only core, and no A78AE RES1 bit lies outside it, so
the mask is a safe superset (Orin UEFI runs the kernel at EL2, so `SCTLR_EL1` was never
initialised → an absolute value, not an RMW).

**Call site (`main.rs::tegra_early_stop`).** After JM4 (GIC-600 + generic timer up, timer IRQ
proven at EL2), the terminus is now: `fbcon::detach()` → banner → `boot_tegra::drop_to_el1(
mmu.ttbr0)` → `percpu::init(0)` (now `TPIDR_EL1`) → `exceptions::install()` (now `VBAR_EL1`) →
`sched::run_capstone_boot_core(0)` (never returns). `percpu`/`exceptions` pick the EL from
`CurrentEL` at runtime (JC3), so they need no change. **JM5's `CPU_ON` SMP is deliberately not
invoked on this path**: on the real Orin the first `CPU_ON` RAS-faults (BL31/MCE, external
firmware) and powers the box off *before returning*, which would prevent ever reaching CAPSTONE;
JM6 is single-core by design. `smp_virt` stays compiled for tegra — it is simply not called.

**Metal verdict — ⛔ FAILED (dark hang at the drop; 5 Peter-attended boots, 2026-07-05).** On the
real Orin the boot core **dark-hangs at the EL2 → EL1 drop.** Every line up to and including
`:: tegra: JM6 — dropping … ::` prints cleanly — JM3 (EL2 MMU), JM4 (GIC/timer), and the heap init
(`:: KERNEL HEAP ALLOCATED ::`) all run on silicon — then nothing. Captures:
`target/serial-orin-jm6-FAIL{,2,3,4}-*.log`.

*Localization (what the 5 boots established):*
- **Monitor-independent** — headless reboots (matching the JM3/JM4 baseline) hang identically. (With a
  monitor the firmware publishes a GOP where headless publishes none, but the kernel boots `fb_addr=0`
  either way; the hang is unchanged.)
- **The `eret` reaches EL1** — an illegal exception return would have faulted to `VBAR_EL2` (which
  `mmu_tegra` set) and printed a syndrome; it does not. So the transition to EL1 completes.
- **The first EL1 instruction fetch aborts** — a diagnostic build armed `VBAR_EL1` with `mmu_tegra`'s
  bounded fault printer *before* the eret, and a second build `eret`ed into a naked EL1 stub that
  raw-writes `JM6` to UARTC as its first instructions (no stack, no calls). **Both stayed dark** — so
  `.text` is unfetchable/unexecutable at EL1 the instant the drop lands (the vector fetch aborts too).
- **`SCTLR_EL1` is not the sole cause** — switching from the absolute A72 RES1-mask value to
  `mmu_tegra`'s **metal-proven `SCTLR_EL2` RMW** (`read | M|C|I`) changed nothing.

*Root cause (JM6b, 2026-07-06) — the "only in AP[1]" dismissal was exactly backwards.* The reused
`L1`'s RAM leaves set descriptor bit 6 (`EL2_AP1_RES1` — AP[1] is RES1 in the single-privilege EL2
regime). Reinterpreted under EL1&0, bit 6 is AP[2:1]=`0b01` = **EL0 read-write** — and the VMSA
(Arm ARM DDI 0487, stage-1 instruction access permissions) **forces PXN=1 for any region writable at
EL0**, regardless of the descriptor's PXN bit and of `SCTLR_EL1.WXN`. "No EL0 exists yet" is
irrelevant; the rule is unconditional and base-Armv8 (Linux relies on it: the kernel never executes
user-writable memory). So every RAM GiB was privileged-execute-never at EL1: the first post-eret
fetch took a permission-fault instruction abort, and the armed `VBAR_EL1` vector — in the same
unexecutable RAM — could not fetch its handler either (recursive abort → dark). This explains **all**
the localization bullets above: eret completes, the very first EL1 fetch aborts, both instruments stay
dark, and no `SCTLR_EL1` variant matters. QEMU could not catch it (no Tegra machine model); the virt
twin was green because `boot_virt` builds its fresh table with the EL1 recipe (AP[2:1]=`0b00`).

*The fix (JM6b).* `mmu_tegra::init` now builds the **EL1-precise twin `L1_EL1`** (RAM AP[2:1]=`0b00`
EL1-executable, Device UXN|PXN, same RAM-GiB mask, cleaned to PoC) next to the live EL2 `L1` — which
is deliberately **not modified**: clearing AP[1] in a live single-privilege-regime table would be
writing a RES1 descriptor bit out from under the running EL2 walker. `boot_tegra::drop_to_el1` takes
`MmuInfo::ttbr0_el1`. Instrumentation retained for the metal boot (investigation-plan items 1–2,
executed): `tegra_early_stop` prints a **pre-drop line at EL2** — `HCR_EL2`, `ID_AA64MMFR1_EL1.VH`
(confirms non-VHE handoff, i.e. the `*_EL1` arms were not E2H-redirected), `TTBR0_EL1`, and the
read-back `L1_EL1[0]` / `L1_EL1[code-GiB]` descriptors — arms `VBAR_EL1` at `mmu_tegra`'s bounded
EL1 fault printer **before** the eret (under the fixed table the handler is fetchable, so a residual
landing fault prints a syndrome instead of hanging dark), and prints an **EL1 landing line**
(`CurrentEL` + live `SCTLR_EL1`) as the first EL1 serial output on Orin silicon.

**✅ Metal verdict — CONFIRMED (first boot, 2026-07-06, capture `target/serial-orin-jm6b.log`).** The
attended Orin boot ran the complete predicted chain: JM3 mmu live (EL2) → JM4 GIC/timer LIVE → heap →
`:: tegra: JM6b pre-drop — HCR_EL2=0x88000038 MMFR1.VH=1 TTBR0_EL1=0x25e5eb000
L1_EL1[0]=0x60000000000405 L1_EL1[9]=0x240000701 ::` → `:: tegra: JM6b — EL1 landing: CurrentEL=1
SCTLR_EL1=0x30d01805 ::` → `VBAR_EL1 = 0x25e5c3800` → **CAPSTONE 6/6 PASS at EL1** — the first time
the scheduler runs on Orin silicon. The pre-drop dump validates the diagnosis end to end: the twin
table is a distinct page from the EL2 `L1` (`0x25e5eb000` vs `0x25e5ea000`); the code-GiB leaf
`0x240000701` decodes to PA GiB 9 + AF + inner-shareable + Normal-WB + block with **AP[2:1]=0b00**
(EL1-executable — the fix); the device leaf carries UXN|PXN. Two facts worth keeping: `MMFR1.VH=1` —
VHE exists on the A78AE but the handoff regime was non-VHE (the `*_EL1` arms landed, as the JM3-based
exclusion argued); and the firmware+JM4 `HCR_EL2` was `0x88000038` — **TGE (bit 27) was set**, so the
drop's bare `HCR_EL2 = RW-only` write was load-bearing (an eret with TGE=1 would have been an illegal
return). The scheduler banner prints "(virt)" on Orin — a known cosmetic (hardcoded string in
`run_capstone_boot_core`), left for a follow-on.

**Regression bar (all held, QEMU).** `./arroyo check` both arches; `UNAOS_TEGRA=1 ./arroyo check`
both legs + `esp-jetson` link. virt (`UNAOS_GICV3=1 test-arm 45`): SMP 3/3 + the JC3 drop +
`VBAR_EL1 = 0x7c38c000` + CAPSTONE 6/6 — **byte-identical** to JC3 (same `VBAR_EL1` address, so
the virt binary layout is unshifted). Pi (`kernel8-test 30`): **sorted-diff 0** (the Pi *binary*
hash shifts only because a longer `main.rs` comment moves embedded panic/`Location` line-number
strings; the serial log — the behaviour — is unchanged). x86 (`test 25`): MISSION SUCCESS. All
JM6 code is `tegra`-gated (a new `boot_tegra` module, a tegra arm on the `sched` cfg gate, and the
tegra-only `tegra_early_stop` body), so every non-tegra build's cfg set — and thus its output — is
unchanged.

### JM7 — Orin video: the GOP framebuffer through the tegra tables (⛔ **blocked on firmware: the GOP is BltOnly**)

With a monitor connected at boot, NVIDIA's UEFI publishes a GOP and the bootloader hands its
framebuffer to the kernel (`BootInfo::framebuffer_*`); `fbcon` — the boot-log mirror every
`serial_println!` already writes through — has been drawing to it since `kernel_main` step 0 under
the UEFI map. JM7 makes that survive the kernel's own translation regimes, turning the monitor into
a live boot console on the Orin:

- **`mmu_tegra::build_l1` step 2b** force-marks the GOP's GiB range into the RAM-GiB mask (the GOP
  carveout can sit in a Reserved region the RAM scan skips), so both the live EL2 `L1` **and the EL1
  twin `L1_EL1`** map it — the mirror works before *and after* the JM6b drop. Mapped Normal-WB (a
  1 GiB block cannot carry a separate attribute without a new MAIR index); CPU-write → scanout
  coherency rides fbcon's existing damage-tracked `flush_range` → `dc cvac` (the Pi recipe;
  `arch::flush_framebuffer_range` is unconditional on aarch64). Headless boots (`fb addr=0`): the
  mask is untouched and fbcon stays inert — behavior identical to JM6b.
- **`tegra_early_stop`** prints the GOP handoff (`:: tegra: JM7 — GOP fb addr=… size=… WxH stride
  bpp ::`) and **no longer detaches fbcon** before the drop (contrast JC3/virt, whose EL1 map omits
  the fb) — the monitor shows the pre-drop dump, the EL1 landing line, and the CAPSTONE run live.
- **Metal verdict (2026-07-06, monitor on the DP→HDMI cable, capture `serial-orin-jm7.log`): the
  kernel side is confirmed safe and correct, but NO PIXELS — NVIDIA's UEFI GOP exposes no linear
  framebuffer.** The bootloader's GOP log shows 5 modes, EDID read fine (the monitor's native
  1920×1200 was detected and current), but every mode is BltOnly — `usable()` found no Rgb/Bgr
  mode to set, and the active mode's `frame_buffer()` path correctly reported *"active mode has no
  linear framebuffer; booting without a display"*. The kernel received
  `fb addr=0x0 size=0x0 1920x1200 stride=2048 bpp=4` (mode info without a surface), fbcon stayed
  inert, and the boot ran headless-identical: EL1 landing + CAPSTONE 6/6 again. Conclusion:
  **video-via-GOP is impossible on this firmware**; real Orin video means going around the GOP to the
  live scanout. **Resolved in §JD1** (below): the firmware does not withhold the framebuffer, it hands
  it off through the DTB (`simple-framebuffer`, the SIMPLEFB handoff), so UnaOS **inherits** the live
  scanout base+geometry from the device tree — no need to allocate a surface or re-program the DC. The
  JM7 code stays: correct, inert when `fb addr=0`, and the mapping/flush machinery JD1 reuses unchanged.
- Out of scope, documented for the follow-on: interactive console/GUI on Orin (input), and real USB
  keyboard/mouse — the Orin's built-in ports are **Tegra XUSB** (a platform controller needing
  firmware/phy bring-up, NOT the PCIe xHCI the kernel already drives); that is its own arc.

### ORIN-VUG-RAS — carveout-aware kernel heap (the SNOC RAS "Carveout" lockup) — **code fix, metal-owed**

Running `vug` from the JD2 Orin shell killed the box a few frames in: `RAS Uncorrectable Error in
SNOC … SERR = Illegal address (software fault) … IERR = Carveout Uncorrectable Error … ADDR =
0x80000000be055a80`, cores powered off. The RAS is a *FillWrite* — a dirty cache line evicted to a
protected DRAM carveout — which is why it lands **after** `:: VUG: crystal live … exit clean ::` and
the first meter window print: the offending store went into the D-cache frames earlier and only
faulted on writeback.

Root cause: the kernel heap was backed by a firmware carveout. NVIDIA's UEFI reports several
firewall-protected low-DRAM carveouts (TZ / BPMP / DCE / …) as ordinary `Conventional` (Usable)
memory, so `arch::memory::init`'s naive *"first Usable region ≥ `HEAP_SIZE`"* pick can seat the
48 MiB heap on protected DRAM. The interactive console never wrote the offending page (it damages
only small text rectangles); `vug`'s per-frame `String` formatting + full-frame draws grew live heap
use past the carveout boundary, so `vug` is simply the first workload to store there. The framebuffer
pixel path was audited and is **not** implicated — `FrameBuffer` holds its base as `usize` and does
all offset math in 64-bit, so the "truncated 33/34-bit address" hypothesis was ruled out.

Fix (tegra-gated; every other aarch64 target keeps the original selection byte-for-byte):
- `fdt_tegra::reserved_carveouts` enumerates the DTB `/reserved-memory` carveouts (2 addr + 2 size
  cells) as `(base, size)` ranges — the firewall carveouts UEFI hides inside Conventional.
- `mmu_tegra::select_heap_region` slides a `HEAP_SIZE` window through the Usable regions until it
  finds one clear of **both** the UEFI non-Usable regions **and** the DTB carveouts, emits a
  `:: tegra: HEAP-GUARD — kernel heap [lo, hi) … clear of N carveout range(s) ::` witness line, and
  returns `None` → `memory::init` **fails closed** (`panic!`) if no clean window exists. No
  protection is weakened — this only *narrows* what the heap may claim.
- Limitation: carveouts declared with `size` + `alloc-ranges` (no static `reg`) carry no base and
  can't be excluded from here. The HEAP-GUARD witness prints the final range so an attended sitting
  can confirm the RAS PA (`0xbe055a80`) is outside it; if a firewall carveout is neither UEFI-Reserved
  nor a concrete `/reserved-memory` `reg`, the guarded range is the evidence a follow-up would need.

**Metal-owed:** re-run `vug`/`pulse` from the JD2 shell on the Orin and confirm the HEAP-GUARD line
places the heap clear of `0xbe000000` and the RAS no longer fires. QEMU cannot exercise this (tegra
is metal-only; `virt`/`test-arm` prove only that the non-tegra path is unchanged).

### ORIN-RAS-2 → ORIN-DMA-WINDOW — the heap-guard learns the REAL inbound-DMA window — **code fix, metal-owed**

Boot-5 metal found a *second* RAS class one level up from the carveout fix: seating the heap at the
DRAM base (`0x8000_0000`) put the NIC's DMA rings **below** the PCIe inbound-DMA window, so the fabric
translated ring writebacks to ~`0x0..0x200` and returned *"Error response from slave"* (RAS
Uncorrectable in the IOB, cores off). The interim fix (**ORIN-RAS-2**) made `select_heap_region` prefer
the **highest** clean window rather than the first — data-justified (R22 sitting-2 proved the rings DMA
correctly from a high-DRAM heap ~GiB 9), but the boundary was **folklore**, not derived.

**ORIN-DMA-WINDOW** removes the folklore. The inbound window is DERIVABLE: a DesignWare/Tegra234 PCIe
root complex declares its inbound bus→CPU windows in the DTB `dma-ranges` property.

- `fdt_tegra::pcie_dma_windows` parses the first firmware-`okay` Tegra RC node's `dma-ranges` (rows of
  3 child + 2 parent + 2 size cells = 28 bytes, the same stride the node's `ranges` uses) into the
  parent-side `(cpu_base, size)` inbound window(s). READ-ONLY. Gated to the Tegra-compatible RC
  (`tegra234/194-pcie` / `snps,dw-pcie`) — the same gate `resolve_ecam_base`/`resolve_atu_and_window`
  use — so a foreign/QEMU-virt DTB yields 0 windows. (`nvidia,dma-*` props on Tegra234 are booleans
  like `dma-coherent`, not address windows, so `dma-ranges` is the sole window source.)
- `mmu_tegra::select_heap_region` now applies a **hard constraint**: when windows are derived, the
  chosen heap base must fall fully **inside** one. It computes the highest carveout-clean base
  intersected with the derived windows; a clean base that lies *outside* every window is refused
  (**fail loud**), naming the best out-of-window base so the divergence is diagnosable rather than a
  silent bad placement. Carveout exclusion + fail-closed-on-no-window are otherwise unchanged.
- **Graceful degrade:** no `dma-ranges` / foreign DTB / QEMU-virt ⇒ 0 windows ⇒ the selector falls
  back to the ORIN-RAS-2 highest-clean heuristic and witnesses the degrade
  (`… RAS-2 heuristic — NO PCIe dma-ranges in DTB … degraded …`).
- **Read-only probe** (`UNAOS_DMAWIN`, default-quiet): at NIC init `rtl8168_tegra::dmawin_probe`
  dumps the derived window(s), reads BACK the just-programmed inbound iATU region-0
  BASE/LIMIT/TARGET/CTRL2, and cross-checks the `ram_gib_mask`-derived identity window NET-4h armed
  against the derivation — so the next metal boot confirms `select_heap_region`'s derivation matches
  the hardware the NIC actually DMAs through.

**Expected serial (metal, `UNAOS_NET4=1 UNAOS_TEGRA=1 UNAOS_DMAWIN=1`):**
- `:: tegra: HEAP-GUARD — derived N PCIe inbound-DMA window(s) from dma-ranges; window[0] = [lo, hi) … ::`
- `:: tegra: HEAP-GUARD — kernel heap [lo, hi) … highest clean window INSIDE the derived PCIe inbound-DMA window(s) (RAS-2 boundary now DERIVED, not folklore) … ::`
- `:: PCIE4:   [dmawin] derived inbound window[0] = [lo, hi) … ::`
- `:: PCIE4:   [dmawin] inbound iATU region0 @ … readback: BASE=… LIMIT=… TARGET=… CTRL2=… (enabled=1) ::`
- `:: PCIE4:   [dmawin] programmed identity DRAM window [lo, hi) is INSIDE the N derived dma-ranges window(s); readback BASE/TARGET MATCH the programmed base ::`

**QEMU (no-dma-ranges fallback, `UNAOS_GICV3=1 UNAOS_NET4=1 ./arroyo test-arm`):**
- `:: PCIE4:   [dmawin] no Tegra PCIe dma-ranges in this DTB — inbound-DMA window NOT derivable; heap-guard degrades to the highest-clean heuristic (QEMU-virt fallback path) ::`
followed by `:: CAPSTONE COMPLETE …`.

**Metal-owed:** confirm on the Orin that the derived `dma-ranges` window contains the HEAP-GUARD heap
placement and matches the NET-4h iATU readback (`UNAOS_DMAWIN=1`); QEMU exercises only the fallback +
the non-tegra derivation (tegra is metal-only).

### VUG-RAS-LOCALIZER — force the FillWrite RAS to name its writer (`UNAOS_VUGRAS=1`, instrument-only)

The ORIN-VUG-RAS / ORIN-RAS-2 heap placement moved the box past the *carveout* and *DMA-window* RAS
classes, but a residual **SNOC+ACI FillWrite Uncorrectable** still fires intermittently on the Orin.
Two field captures pinned the difficulty:

- **Boot-13**: fired during a 2nd `vug` run with mouse motion. Fault ADDR `0x80000000be000f80`.
- **Boot-14** (no localizer aboard): fired **at shell entry** — no `vug` run, no mouse, no simmer.
  Fault ADDR `0x800000027724f340`.
- **Boot-15** (localizer aboard): fired **immediately after the first idle-path sweep** (`idle tick 0
  swept`). Fault ADDR `0x800000026b900000` → stripped `0x26b900000` — `0x536000` (5.2 MiB) ABOVE heap
  top `0x26b3ca000`, below the framebuffer `0x279e00000`. In no dumped candidate span.

Two settled facts frame the diagnostic. First, the **XCARVE erratum** (see §JETSON-XCARVE): Tegra234
RAS ADDRs are **record-format** — bit-63 is a record bit, not a poisoned-pointer half. Strip it:
`0x800000027724f340 → 0x27724f340`. That decodes ABOVE the heap top (heap
`[0x2683ca000, 0x26b3ca000)`) and below DRAM top `0x2_8000_0000`. Second, a **FillWrite** RAS fires on
a cache-line **writeback**, so the offending store happened *frames before* the report — the churn
(mouse, simmer) merely forces the eviction that surfaces it.

`UNAOS_VUGRAS=1` (feature `vugras`, default OFF ⇒ code + witnesses vanish, image byte-identical) arms a
**localizer** whose whole job is to make the fault fire *at* the store and to name the address:

1. **Continuous writeback.** A `DC CIVAC` (clean+invalidate to PoC) sweep runs from every path the RAS
   has been seen on — the `vug` frame loop (per frame, `vug.rs`) and the **JD2 console-idle pump**
   (~250 ms cadence, `main.rs` — boot-14's crash path had no `vug` at all). The sweep alternates two
   spans by an invocation counter so no single pass is unbounded: **A = `[heap_lo, heap_hi)`** and
   **B = `[heap_hi, carveout-clipped top)`** (B is `tegra`-gated ⇒ empty on the `virt` gate, so the
   sweep never touches unmapped RAM). Cleaning an already-clean line is harmless — the point is a
   *dirty* line writes back **now**. **Span B is carveout-bounded (VUG-RAS-ANALYZE):** it is clipped to
   the first firewall carveout above the heap (`mmu_tegra::VUGRAS_ABOVE_HEAP_TOP`, published from the
   same carveout set that seats the heap). A raw `[heap_hi, DRAM_top)` sweep would eventually
   `DC CIVAC` a SNOC-protected carveout — and cleaning a firewalled line *is* the FillWrite RAS whether
   or not it is dirty — so an unbounded span B would **self-inflict** the very fault the localizer
   exists to attribute. Real above-heap writes are still surfaced by span A's incidental cache churn.
2. **A candidate-PA table** dumped once at boot (post-heap-init, before the JD2 spawn): heap span, DRAM
   top, framebuffer/scanout base, the `Screen` back buffer, the cursor save-under stash, and the full
   xHCI DMA surface — DCBAA, event/command rings, per-slot input/output contexts, transfer rings, HID
   buffers and in-flight `expect_phys` TRBs — **with the enumerating port flagged** (boots 13+14 both
   crashed with a port mid-enumeration; port 7 in the field capture). So a decoded ADDR can be matched
   from the serial capture alone.

This diagnostic **intentionally makes the fault fire earlier** — that is its purpose; the sweep is
read-only and changes nothing with the knob off.

**VUG-RAS-ANALYZE verdict — the boot-15 RAS is H2 (the sweep REVEALED it, did not CAUSE it).** The
localizer fired at `idle tick 0`. By the sweep's parity (`vugras::sweep_one`: `tick & 1 == 0 ⇒`
span A), **tick 0 sweeps span A = the heap only**; span B (the only span covering the fault
`0x26b900000`) runs on odd ticks and had **never executed** when the RAS fired (the boot witness also
sweeps span A only). The heap is carveout-clear by construction (`select_heap_region`), so a `DC CIVAC`
over span A cannot fault at a protected address — the sweep provably never touched `0x26b900000`. The
fault is therefore a **real earlier store/DMA** whose dirty line was surfaced by the span-A clean's
incidental cache churn (the FillWrite fires on writeback). A code survey found `0x26b900000` is **not**
produced by any allocator arithmetic (every xHCI ring/buffer is heap-backed, inside `[heap_lo,heap_hi)`;
there is no `heap_top + offset` or frame allocator): it is a **kernel-image `.bss`/load-extent address**,
image-layout-correlated — the same class the `XCARVE_RELINK_PAD` (`xusb_tegra.rs`) shifts the image to
chase. Candidate writers are DMA/CPU targets that live in `.bss` rather than the heap (the xHCI event
ring / ERST, or the image load tail). This is the ORIN-VUG-RAS / JETSON-XCARVE "store into
protected DRAM near the image extent" class, **not** an allocator miscomputation and **not** (per this
survey) the NET-4m rx path. Pinning the exact `.bss` writer and relinking/relocating it is the
**XCARVE arc's** work (it touches shared xHCI/core files outside the jetson lane); VUG-RAS-ANALYZE's
in-lane fix is the carveout-bounded span B above, which makes the localizer sound so the next boot
attributes `0x26b900000` to the writer and not to the sweep.

**~~RESOLVED (R23s1, §JETSON-XCARVE "XCARVE-SNOC FIX")~~ — REOPENED (XCARVE-2, boot-19 false-confirm):**
the event-ring + ERST heap move (commit `425090fd`) *is* a KEEP — every xHC DMA structure is now
heap-backed — but it was **NOT the writer**. The "confirmed fixed" reading came from **boot 19, which
died earlier on the `0x200` NET RAS and never reached the idle/sweep path**; boot 20 reached it and
`0x26b900000` **refired**. The `.bss`/event-ring lead is therefore refuted: the store target survives a
move that relocated every heap-adjacent DMA structure, so the writer is neither the event ring, the
ERST, nor any heap-backed buffer. Cross-link to the NET `0x200` defect is separately refuted by
span-parity (span A = heap-only ran clean). The writer remains **UNIDENTIFIED**; the hunt below switches
from decoding the record-format ADDR (settled — XCARVE erratum, do not re-chase) to **store-site
bracketing**.

#### XCARVE-2 — store-site bracketing (`UNAOS_VUGRAS=1`, instrument-only)

Rather than ask *what PA is `0x26b900000`* (answered), XCARVE-2 asks *what code stored to it, and when*.
Three brackets, all tegra-gated behind `UNAOS_VUGRAS` (default-quiet: zero VUGRAS lines knob-off), added
in `vugras.rs` (+ the phase call sites in `main.rs`):

1. **Spatial bisection.** `bisect()` splits a span into `SUBSPANS` (12) witnessed sub-spans, `DC CIVAC`-ing
   each in turn with a `sub-span k/12 [lo,hi) swept` line. When the dirty line is cleaned the RAS
   FillWrite fires *on that sub-span's clean*, so the **last `sub-span k/12` line before the fault pins
   the dirty line to ~1/12 of the span**. `boot_witness` bisects **span B** (the above-heap span that
   covers `0x26b900000`); `core_witness` bisects **span A** (the heap — always mapped, so the QEMU gate
   exercises the machinery too).
2. **Single-line tripwire.** `tripwire()` `DC CIVAC`s exactly the `0x26b900000` line (± a few neighbor
   lines) with its own witness. Known carveout-free RAM (5.2 MiB above heap top, below the framebuffer)
   and identity-mapped Normal-WB, so it is safe to run at *every* bracket point — if the store has landed,
   the RAS fires *inside the tripwire call*.
3. **Temporal bracketing.** `phase(name)` runs the tripwire + span-B bisect at named boot-phase
   boundaries — **post-mmu, post-heap-init, post-pcie, post-net, post-xhci-attach, shell-entry**. The
   interval between the last phase that swept clean and the phase whose tripwire/bisect fires the RAS
   names the code region that made the store.

**Identity witness.** `pa_identity_witness()` (one-shot, in `boot_witness`) reports, for each known
region (heap, span-B, framebuffer, cursor stash), whether `0x26b900000` falls inside it — and if **nothing
maps it**, says so explicitly: the store is then through a **wild/stale pointer** and the temporal bracket
is the decisive evidence, not an owning allocation.

**RO-map hard tripwire (brief step 4): DISARMED.** Read-only-mapping the containing page so the store
faults with ELR = the store site would need a page-table edit in `mmu_tegra` and **cannot be validated on
the QEMU gate** (`virt` has no such above-heap RAM and never runs the tegra identity map), so arming it
blind risks perturbing a legitimate mapping on the only platform where it runs. The DC-CIVAC tripwire +
bisection + phase brackets localize the store without touching page permissions; a future arc can arm the
RO-map once the identity witness has established (on metal) whether the page is ever legitimately written.
Witnessed either way (`:: VUGRAS: XCARVE RO-map hard tripwire — DISARMED … ::`).

**Expected serial (metal, boot 21+, `UNAOS_VUGRAS=1 UNAOS_TEGRA=1`):** the boot-witness table (below) now
also carries `:: VUGRAS: XCARVE identity — target line 0x26b900000 (record ADDR 0x800000026b900000) ::`
followed by the region checks (or the NOT-inside/wild-pointer line), the RO-map DISARMED line, and
`:: VUGRAS: sub-span k/12 [lo,hi) swept (span-B …) ::`. Each phase prints
`:: VUGRAS: === phase <name> === ::`, `:: VUGRAS: tripwire @ <name> — line 0x26b900000 (+/-192 B) swept ::`,
and its span-B sub-span lines. **Reading the capture:** find the RAS; the **last `phase`** and the **last
`sub-span k/12`** printed before it name *when* (which code region) and *where* (which ~1/12 PA window) the
store landed. A tripwire line immediately preceding the RAS with no intervening code means the store
happened in the phase whose name that tripwire carries.

**Expected serial (metal, `UNAOS_VUGRAS=1 UNAOS_TEGRA=1`):**
- `:: VUGRAS: boot witness — RAS candidate PA table (bit-63-stripped decode) ::`
- `:: VUGRAS: heap span [lo,hi) 48 MiB; tegra DRAM top 0x280000000 ::`
- `:: VUGRAS: above-heap sweep span B [heap_hi,top) N KiB — carveout-clipped (never DC-cleans firewall fabric) ::`
- `:: VUGRAS: framebuffer/scanout base 0x… len 0x… ::`
- `:: VUGRAS: cursor save-under stash [lo,hi) ::`
- `:: VUGRAS: xHCI DCBAA=0x… event_ring_base=0x… enum_cmd_trb=0x… enumerating_port=N stage=… ::`
- `:: VUGRAS: xHCI slot S port 7 <== enumerating in_ctx=0x… out_ctx=0x… desc_buf=0x… … ::` (+ per-ring/expect lines)
- `:: VUGRAS: Screen back buffer [lo,hi) ::` (when the console/vug builds the `Screen`)
- `:: VUGRAS: idle tick N swept ::` / `:: VUGRAS: frame N swept ::` bracketing the fatal frame/period
- `:: VUGRAS: {frame,idle} sweep cost — span {heap,above-heap} [lo,hi) M MiB in C cycles (~T ms) ::` (once per span)

**QEMU (`UNAOS_GICV3=1 UNAOS_VUGRAS=1 ./arroyo test-arm`):** the `virt` boot drives neither `vug` nor
JD2, so the headless witness runs from the CAPSTONE boot core (`arch::sched::run_capstone_boot_core`,
alongside the VUG-HONESTY witness): it dumps the heap/cursor candidate lines and sweeps span A once —
`:: VUGRAS: witness sweep cost — span heap [0x40000000,0x43000000) 48 MiB in ~1.3M cycles (~0 ms) ::` —
then `:: CAPSTONE COMPLETE …`. QEMU models no caches, so `DC CIVAC` is a loop no-op; the metal cost is
memory-bandwidth-bound (measure and witness once per span from the capture).

**Post-mortem decode procedure** (from a serial capture with a RAS at fault ADDR `A`):
1. **Strip bit-63:** `A' = A & 0x7FFF_FFFF_FFFF_FFFF` (the XCARVE record bit — never treat it as an
   address bit). E.g. `0x800000027724f340 → 0x27724f340`.
2. **Bracket the fault:** the last `:: VUGRAS: {frame,idle} N swept ::` before the RAS is the
   frame/period whose writeback surfaced it — the offending store is within that window.
3. **Match `A'` against the candidate table** (the `:: VUGRAS: …` PA lines nearest boot): which named
   span `[lo,hi)` contains `A'`? Heap-but-not-a-named-buffer ⇒ a transient heap allocation; inside a
   named xHCI ring/context/buffer ⇒ that DMA structure; inside the Screen back buffer / cursor stash ⇒
   the double-buffer or cursor store. If `A'` is **above** `heap_hi` and in no named span (the boot-15
   `0x26b900000` case), it is **not** a heap allocation: it is a kernel-image `.bss`/load-extent address
   (image-layout-correlated — cross-check against the map file and the `XCARVE` shift). Note the
   carveout-clipped span-B witness bounds where the sweep *could* have touched: if `A'` lies at/above
   that clip, the sweep never cleaned it and the RAS is a real writer's natural-eviction writeback.
4. **Correlate with enumeration:** if the flagged `enumerating_port` (port 7 in boots 13+14) owns a
   context/ring/buffer near `A'`, test the "mid-enumeration reset-settle writeback" correlation.

#### XCARVE-3 — the boot-21 verdict: `0x26b900000` is protected carveout DRAM, not a software store (**code fix, always-on; metal-owed**)

The XCARVE-2 store-site bracketing answered the question it was built to answer — but not the way the
hunt assumed. **Boot-21 (`UNAOS_VUGRAS=1 UNAOS_TEGRA=1`) fired the RAS from the very first bracket, the
`post-mmu` tripwire's own `DC CIVAC`, with none of our own code yet run** (no heap, no PCIe/net/xHCI, no
`vug`):

```
:: VUGRAS: === phase post-mmu ===
… SNOC RAS Uncorrectable, Status=0xec00030d,
   SERR = Illegal address (software fault), IERR = Carveout Uncorrectable Error: 0x3,
   MISC1=0x9d0842000000000, ADDR=0x800000026b900000
… EL3 sdei_dispatch_event returned -1 … core powered off
```

**There is no software writer.** `IERR = Carveout Uncorrectable` + `SERR = Illegal address` from the SNOC
is the fabric rejecting *any* cache-line traffic to a firmware-protected carveout — the tripwire's clean
was simply the first cache operation to touch it. Our tegra RAM map covers `0x26b900000` as an ordinary
Normal-WB **cacheable** 1 GiB block (GiB 9), so a fill, a speculative allocation + later writeback, or a
`DC` sweep all reach it and all are rejected. This exonerates every earlier lead: the `.bss`/event-ring
writer theory (`425090fd` is a KEEP, unrelated), the record-format ADDR decode (settled), the NET `0x200`
class (separate). Every prior `0x26b900000`-family RAS (boots 13/14/15/20) was just *whatever first made
the cache touch the hole*.

**The fix (always-on correctness, not a diagnostic — runs knob-off):** punch the carveout out of the
cacheable map.

- **Extent** (`mmu_tegra::resolve_carveout_hole`): mine the DTB `/reserved-memory` carveouts (the set
  `select_heap_region` already trusts) for one that COVERS the RAS PA — used verbatim, `source = DTB`. If
  the DTB declares no reservation over the PA, fall back to a **conservatively-bounded QUIRK**: the aligned
  2 MiB block (the L2 granule) containing the PA, `source = QUIRK`. The block cannot reach the heap top
  (~`0x26b3ca000`, below it) or the framebuffer carveout (`0x279e00000`, well above). Witnessed
  DTB-vs-QUIRK: `:: tegra: XCARVE-3 carveout hole EXCLUDED — [lo,hi) N MiB unmapped from GiB 9 (source: …)
  … ::`.
- **Exclusion** (`mmu_tegra::install_hole_l2`): the window is sub-GiB, so the containing GiB is
  sub-divided into an **L2 table (512 × 2 MiB)** — every block Normal-WB RAM **except** the block(s) the
  hole intersects, left **invalid (unmapped)**. Unmapped, not Device: an unmapped VA has no valid
  translation, so the MMU can never fill, speculate into, or write back the line — the fabric is never
  touched (Device is non-cacheable and also safe, but leaves a live translation a stray access could
  reach; nothing legitimate lives in the window). Applied to BOTH the live EL2 `L1` and the EL1-precise
  twin `L1_EL1`, cleaned to PoC like the other tables. On the Orin the framebuffer shares GiB 9 with the
  hole, so `map_fb_region`/`map_mmio_window` now treat a **table descriptor** (`is_table_desc`) as
  already-covering RAM and never overwrite it with a 1 GiB block (which would re-map the hole).
- **Heap/span coherence:** the resolved hole is latched (`mmu_tegra::carveout_hole`) and fed into
  `select_heap_region`'s carveout set, so the heap never seats over it and `VUGRAS_ABOVE_HEAP_TOP` clips
  span B **below** it — the localizer sweeps can never `DC CIVAC` the protected window.
- **Diagnostics retargeted (VUGRAS, knob-gated):** the single-line `tripwire` no longer issues a CMO into
  the target — a `DC CIVAC` to the now-unmapped VA would translation-fault — it witnesses the exclusion
  instead (`… line 0x26b900000 is inside the XCARVE-3 excluded carveout … UNMAPPED, NO CMO issued …`). The
  phase brackets + identity witness stay; `pa_identity_witness` reports the target **IS** the excluded
  carveout (not a wild pointer), and the RO-map hard tripwire is now **MOOT** (no page to protect). The
  always-on `XCARVE-3 … EXCLUDED` banner line is the correctness witness; the VUGRAS lines remain default-
  quiet.

**QEMU:** `virt` has no such carveout, so `resolve_carveout_hole` finds no DTB match and the hole logic is
`tegra`-gated — the map is byte-identical and no `XCARVE-3` line prints (verified: `UNAOS_GICV3=1
UNAOS_VUGRAS=1 ./arroyo test-arm` shows only the span-A bisect, no tegra lines). **Expected boot-22
(metal, `UNAOS_TEGRA=1`):** the `mmu regs` banner, then `:: tegra: XCARVE-3 carveout hole EXCLUDED …
(source: DTB|QUIRK) …`, a **clean `post-mmu` phase (no SNOC RAS)**, and — the boot now surviving past the
MMU — the NET-4q lease oracle reaching its first real run. Metal-owed: confirm boot-22 clears the RAS and
records the hole source (DTB vs QUIRK) so a future arc can tighten the QUIRK to the firmware's true extent
if the DTB stays silent.

#### XCARVE-6 — one window is not enough: retire the whole class (**structural, always-on; metal-owed**)

Boot-24 proved the XCARVE-3 exclusion end-to-end for `0x26b9`, but boot-25 died on the **boot-13 `0xbe`
family** (`ADDR=0x80000000be0d6c60` / `…6c70`), and a boot-25 rerun under `vug`/`simmer` load added a
third point `0x80000000bf77a500`. Same class: SNOC `Carveout Uncorrectable` + `Illegal address`, no
software writer, cache traffic touching a firewalled window our Normal-WB map covers.

**Decode verdict (step 1, honest).** The record-format ADDR strips **bit-63** only (§JETSON-XCARVE): none
of the three ADDRs sets any other high bit, so bit-63-strip yields the real PA directly — `0xbe0d6c60`,
`0xbe0d6c70`, `0xbf77a500` — **face-value**, all inside the **first DRAM GiB (GiB 2, `0x8000_0000..
0xC000_0000`)**, *not* a near-DRAM-top reinterpretation. The three points span `0xbe000000..0xbfffffff`
(~30 MiB), consistent with a single **VPR-shaped 32 MiB carveout `[0xbe000000, 0xc0000000)`** at the top of
GiB 2 (ending exactly at the GiB boundary — no straddle). Face-value is the correct decode for this family
(a record-format near-top decode would land above DRAM, which none of the ADDRs do). It fires under heavy
cache/eviction load, exactly the no-software-writer speculative-fill/writeback mechanism XCARVE-3 settled.

**The structural fix (prefer over one more quirk).** XCARVE-6 generalizes the XCARVE-3 single-hole
machinery to a **SET** of excluded windows so any firmware-declared protected window can never be cacheable:

- **Set** (`mmu_tegra::resolve_carveout_holes`): (1) the PRIMARY `0x26b9` QUIRK (slot 0, unchanged — keeps
  `carveout_hole()`/heap-guard/VUGRAS keyed exactly as before); (2) the XCARVE-6 `0xbe` window — a
  DTB-covering node if declared (`source = DTB`), else the full **32 MiB QUIRK `[0xbe000000, 0xc0000000)`**
  (`source = QUIRK`) bounding all three observed ADDRs; (3) the STRUCTURAL generalization — **every DTB
  `/reserved-memory` carveout that falls inside a RAM GiB**, deduped against the quirks. The **framebuffer**
  carveout is never punched (it is CPU-written scanout, not a no-touch firewall window — any DTB node
  intersecting `[fb, fb+size)` is skipped).
- **Exclusion** (`mmu_tegra::install_carveout_holes`): each RAM GiB that contains ≥1 window is sub-divided
  into its own **L2 table (512 × 2 MiB)** — a block is left **invalid (unmapped)** iff it intersects ANY
  window, else Normal-WB RAM. Windows sharing a GiB share that GiB's table; **one L2 pool slot per split
  GiB** (Orin DRAM = GiB 2..=9, the two quirks land in GiB 2 and GiB 9). Applied to BOTH the live EL2 `L1`
  and the EL1-precise twin, each used slot cleaned to PoC. `map_fb_region`/`map_mmio_window` already skip a
  **table descriptor** (`is_table_desc`), so a split GiB is never re-flattened to a cacheable 1 GiB block.
- **Cost (bounded).** L2 pool = `MAX_SPLIT_GIB = 8` tables × 4 KiB × 2 (live + EL1 twin) = **64 KiB** static
  BSS; the hole set is `MAX_HOLES = 32`. Both bounds exceed the observed handful; overflow of either is
  **witnessed, never silently dropped** (`hole_dropped` → `:: tegra: XCARVE-6 WARNING — N … DROPPED …`).
- **Witness (no-silent-drop, XCARVE-5 law).** The always-on banner lists **every** excluded window:
  `:: tegra: XCARVE-6 carveout exclusion — N protected window(s) UNMAPPED …` then one
  `:: tegra:   window[i] [lo,hi) K KiB @ GiB g (source: DTB|QUIRK) ::` per window. `carveout_holes()`
  publishes the full set; the VUGRAS identity witness mirrors it (`:: VUGRAS: XCARVE-6 excluded set — N …`).

**QEMU:** `virt` has no such carveouts, the set is empty, the map is byte-identical, no `XCARVE-6` line
prints (verified: default `test-arm`, `UNAOS_GICV3=1 UNAOS_VUGRAS=1 test-arm`, and `UNAOS_GICV3=1
UNAOS_WITNESS=1 UNAOS_VNET=1 test-arm` all green, CAPSTONE PASS). **Expected boot-26 (metal,
`UNAOS_TEGRA=1`):** the `mmu regs` banner, then `:: tegra: XCARVE-6 carveout exclusion — N protected
window(s) UNMAPPED …` with a `window[…]` line for the `0x26b9` GiB-9 window AND the `0xbe000000` GiB-2
32 MiB window (plus any declared DTB carveouts), a **clean `post-mmu` phase and clean shell+idle (no SNOC/
ACI RAS)** through the `vug`/`simmer` load that fired boot-25. Metal-owed: confirm boot-26 clears both the
`0x26b9` and `0xbe` families and record whether the DTB declares the `0xbe` window (QUIRK → DTB tightening).

#### XCARVE-7 — boot-26: XCARVE-6 punched the framebuffer; make `map_fb_region` L2-aware (**code fix, always-on; metal-owed**)

Boot-26 cleared the `0x26b9` and `0xbe` RAS families — but died a new way. The XCARVE-6 exclusion set
listed five windows, one of them `window[4] [0x279e00000, 0x27a760000) 9600 KiB @ GiB 9 (source:
DTB /reserved-memory)` — **that window is the framebuffer**. Two facts collided: (a) the fb-skip guard in
`resolve_carveout_holes` keys on `boot_info.framebuffer_addr`, but THIS boot took the loader's "booting
without a display" path and published `framebuffer_addr = 0`, so `hits_fb` never matched and the fb's DTB
`/reserved-memory` node was punched like any other carveout; (b) the kernel's fb does not come only from
BOOT_INFO — `jd1_survey` inherits the firmware scanout from the DTB `simple-framebuffer` node — so the
kernel later called `map_fb_region` on that very carveout. The GiB was an L2 split, `map_fb_region` skipped
it wholesale on `is_table_desc` (XCARVE-6's "no framebuffer ever lives in a punched block" assumption), the
fb's 2 MiB block stayed invalid, and the first scanout write faulted:
`ESR=0x96000046 (EC=0x25, WRITE, translation L2) FAR=0x279e00000`, right after the banner.

**Root shape.** Exclusion-time fb-guarding can never be complete — the fb can arrive by the DTB/JM7 path
with `BOOT_INFO.framebuffer_addr == 0`. The authoritative fix must be at MAP time, where the real fb PA is
known.

**The fix (`mmu_tegra::map_fb_region`, `mmu_tegra::repair_fb_l2`).** When a GiB the fb span covers holds a
TABLE descriptor (an XCARVE-3/6 L2 split), `map_fb_region` no longer skips it — it walks that GiB's L2 and
re-maps **every INVALID 2 MiB block intersecting `[pa, pa+size)`** back to Normal-WB RAM (attr for the
active EL), on BOTH the live table and the EL1-precise twin (each has its own L2 in the pool), with
`clean_desc` per written entry; the caller's trailing `dsb sy` + regime TLBI publish them. Blocks OUTSIDE
the fb span are untouched, so every protected window stays excluded — the L1 entry remains a valid TABLE
descriptor, never re-flattened to a 1 GiB block. `map_mmio_window`'s Device path keeps the old whole-GiB
skip (MMIO never lives in a RAM-split GiB).

- **Belt (QUIRK disjointness).** Before re-mapping a block, `quirk_hits_block` checks it against the latched
  QUIRK (`source = QUIRK`) windows (`0x26b9`, `0xbe`). A framebuffer overlapping a firewall carveout is a
  **genuine conflict**, not something to paper over: the block is **refused** (left unmapped) and witnessed
  loudly — `:: tegra: XCARVE-7 CONFLICT — fb span […] overlaps QUIRK window in block […]; repair REFUSED …`.
  DTB (`source = DTB`) windows are NOT a bar — the fb carveout is itself a `/reserved-memory` node, and
  re-mapping its block IS the fix.
- **Belt at punch time (disposition).** A node-name skip
  (`"framebuffer"`/`"simple-framebuffer"`) at exclusion time would need `fdt_tegra::reserved_carveouts` to
  thread each node's name string through (a signature + classifier change) — **not cheap**, and not needed:
  the L2 repair re-maps any punched fb block whatever the DTB called the node. So the punch-time guard keeps
  only the BOOT_INFO check; correctness rides on the repair. Documented in `resolve_carveout_holes`.
- **Witness.** `:: tegra: fb L2 repair — N block(s) re-mapped in GiB g [lo,hi) ::` when N > 0.

**QEMU:** `virt` has no carveouts → empty set → no L2 split → `map_fb_region` never sees a TABLE descriptor,
so the repair path is inert and the map is byte-identical (verified: default `test-arm`, `UNAOS_GICV3=1
UNAOS_VUGRAS=1 test-arm`, `UNAOS_GICV3=1 UNAOS_WITNESS=1 UNAOS_VNET=1 test-arm` all green, CAPSTONE PASS).
**Expected boot-27 (metal, `UNAOS_TEGRA=1`):** the XCARVE-6 exclusion banner still lists (or skips) the fb
window; then `:: tegra: fb L2 repair — N block(s) re-mapped in GiB 9 [0x279e00000,…) ::`; the JD1
`test_pattern` + fbcon scanout writes now **survive** (no `translation L2` abort at `FAR=0x279e00000`); then
the NET-4s lease + SIMMER/vug survival oracles get their run.

#### XCARVE-8 — boot-27: the 0xbe carveout extends past 0xc0000000; widen the QUIRK to 96 MiB + the straddle fix (**code fix, always-on; metal-owed**)

Boot-27 was the longest run yet — XCARVE-7's fb repair held (scanout clean, JD2 shell on glass, 3008+
SIMMER/vug frames with a live mouse) — and then the `0xbe` family came back **above** the window:
SNOC RAS Uncorrectable (`Status 0xec00030d`, SERR = Illegal address, IERR = Carveout), ACI FillWrite,
`ADDR 0x80000000c0883000` → PA `0xc0883000` — ~8.5 MiB past the XCARVE-6 window top `0xc0000000`. The
observed family now spans `0xbe000f80` (boot-13), `0xbe0d6c60/70` (boot-25), `0xbf77a500` (boot-25-rerun),
`0xc0883000` (boot-27) ≈ 40.5 MiB — the "classic VPR-shaped 32 MiB" guess is **refuted**.

**Why the extent stays a guess (mechanism choice).** (a) A register probe was rejected: the MC GSC
carveout config registers are the honest source, but reading firewalled MC/IMPDEF state from NS-EL2 is
the proven JB1d/JX1 class on this firmware (EL3-gated access → BL31 crash/SError, box reboots), and no
probe is verifiable in QEMU — a boot-risking read to size a window we can simply exclude is a bad trade.
(b) The DTB/UEFI sets were exhausted by XCARVE-3/6: neither declares the `0xbe` window — that is *why*
it is a QUIRK. So (c) the QUIRK is widened to a defensible envelope: **96 MiB `[0xbe000000, 0xc4000000)`**
(64 MiB-aligned top, ~55 MiB headroom over the highest observed hit), and the banner now says the extent
is a guess for every QUIRK window: `source: QUIRK (DTB silent; extent = bounded GUESS)`. A future hit at
or above `0xc4000000` refutes this guess in turn — widen again or finally justify a probe arc.

**The straddle fix (`install_carveout_holes`).** The widened window crosses the GiB 2/3 boundary, and the
XCARVE-6 split-GiB collection keyed on each window's **base** GiB only — the `[0xc0000000, 0xc4000000)`
remainder would have stayed a whole cacheable 1 GiB block, exactly the boot-27 defect reproduced by
construction. The collector now splits **every GiB the span `[hb, hb+hs)` touches**; the per-block punch
loop already intersects per-GiB, so the clip is implicit. GiB 3 now takes a third `L2_POOL` slot
(GiB 2 + 3 + 9 of `MAX_SPLIT_GIB = 8`). XCARVE-5 slot-0 seeding, `MAX_CARVE 192`, and the XCARVE-7 fb
repair are untouched; `quirk_hits_block` is extent-generic, so the repair-refusal belt covers the widened
window automatically.

**QEMU:** `virt` has no carveouts → empty set → byte-identical map, no banner line.
**Expected boot-28 (metal, `UNAOS_TEGRA=1`):** the exclusion banner lists
`window[1] [0xbe000000, 0xc4000000) 98304 KiB @ GiB 2 (source: QUIRK (DTB silent; extent = bounded GUESS))`;
no SNOC RAS from the `0xbe000000..0xc4000000` family under SIMMER/vug load; fb repair line unchanged.

#### XCARVE-9 — the PRIMARY `0x26b9` window's honest extent: the declared-neighbor cap (**code fix, always-on; metal-owed**)

The `0xbe` family had its extent widened by XCARVE-8; the PRIMARY `0x26b9` window still carried the
XCARVE-3 guess — the single 2 MiB L2 granule `[0x26b800000, 0x26ba00000)` around the boot-21 hit.
**Boot-28 run 2 refuted it**: SNOC Carveout Uncorrectable + ACI FillWrite, `ADDR 0x800000026bc5ee90`
→ PA `0x26bc5ee90` — ~2.4 MiB **above** the 2 MiB top, mid-simmer; EL3 powered off two cores and the
machine survived. This is the same too-small-extent class XCARVE-8 fixed for `0xbe`, and the same
mechanism-choice bind applies: no honest extent is readable (DTB/UEFI silent over this PA — that is
*why* it is a QUIRK; MC-register probing is the rejected EL3-crash class).

**But here the geometry gives a bound `0xbe` never had.** The DTB *does* declare the adjacent
carveouts — `[0x26b5f0000, 0x26b7f0000)` below and `[0x26c180000, 0x26c400000)` above — and the
observed family (`0x26b900000`, `0x26bc5ee90`) sits in the *undeclared gap* between them, suggesting
one contiguous protected span ~`[0x26b5f0000, 0x26c400000)`. So XCARVE-9 widens the QUIRK to fill
exactly that gap: **9.5 MiB `[0x26b800000, 0x26c180000)`** (`XCARVE_GIB9_SIZE = 0x00980000`) — top
flush against the declared upper neighbor's base, never overlapping it (the declared windows stay
their own set entries; adjacency is fine). This is a bounded GUESS, said so in the banner; a hit in
the residual `[0x26b7f0000, 0x26b800000)` sliver or above `0x26c400000` refutes it in turn. Heap is
unaffected — it tops at `0x26b3ca000`, below every window here (`select_heap_region` re-proves this
against the same set).

#### XCARVE-10 — boot-34-retry: the span continues past the declared neighbor; the bounded 4 MiB gap window (**code fix, always-on; metal-owed**)

XCARVE-9 assumed the declared upper neighbor `[0x26c180000, 0x26c400000)` capped the family.
**Boot-34-retry (2026-07-21) refuted that assumption**: SNOC Carveout Uncorrectable + ACI FillWrite,
`ADDR 0x800000026c6be4a0` → PA `0x26c6be4a0` — **above** `0x26c400000`, past the declared carveout's
top. Same method as XCARVE-9: no honest extent is readable (DTB/UEFI silent, MC probing the rejected
EL3-crash class), so exclude a bounded GUESS window starting flush at the declared neighbor's top.
XCARVE-10 tried **4 MiB `[0x26c400000, 0x26c800000)`** (`XCARVE_GIB9B_BASE = 0x26c400000`) — an
explicit bounded guess, said so in the banner, refutable at or above `0x26c800000`. Heap
(top `0x26b3ca000`) unaffected. It was refuted within the hour — see XCARVE-11.

#### XCARVE-11 — the four climbing hits: stop chasing, exclude the ENTIRE undeclared gap (**structural, always-on; metal-owed**)

The 4 MiB XCARVE-10 guess was refuted **within the hour**: boot-36-retry hit a RAS at PA
`0x26d03f600` — above `0x26c800000`. Four hits now **climb monotonically**:
`0x26b900000` → `0x26bc5ee90` → `0x26c6be4a0` → `0x26d03f600`. Incremental widening is a refuted
method; each bounded step just moves the wall. The verdict: stop chasing the family granule by
granule — the protected span is (or behaves as) the **entire undeclared gap**. So XCARVE-11 excludes
everything from the declared `[0x26c180000, 0x26c400000)` carveout's top up to the next declared
object above it — the framebuffer/scanout carveout at `0x279e00000` (CPU-written; never excluded):
**`[0x26c400000, 0x279e00000)` = 218 MiB** (`XCARVE_GIB9B_SIZE = 0x0da00000`). The declared windows
(`[0x26b5f0000, 0x26b7f0000)` and `[0x26c180000, 0x26c400000)`) stay their own set entries; the span
actually protected against the RAS family is the whole gap between and above them, now excluded in one
sweep. Heap (top `0x26b3ca000`) and every mapped consumer sit below it; the gap holds nothing we map.
A RAS at or above `0x279e00000` (inside fb) would refute the *static-window model itself*, not the
extent — the escalation is a different arc, not another widening.

**Cross-reference.** The forum-reply revision of 2026-07-22 (`review/unaos-orin-repro-REPLY.md` v3)
draws on the XCARVE-9/10/11 entries above for the undeclared-gap exclusion narrative.

### JX1 result — XUSB first light (⛔ **the block is EL3-fatal to touch post-EBS; BPMP ungate required first**)

The one-boot probe (a guarded read of the xHCI capability block @ `0x0361_0000`, the Linux DT
`usb@3610000` base) answered the keyboard/mouse arc's gating question decisively, in the negative:
after `ExitBootServices`, the **first read fired an SError — ESR `0xbe000011` (EC=0x2F SError,
ISS=0x11) — fatal to EL3**: NVIDIA's BL31 printed "Unhandled Exception in EL3" and a crash dump
(capture `serial-orin-jx1.log`; the boot had run cleanly through JM3/JM4/heap first). UEFI tears
its USB stack down at handoff and the XUSB partition is clock-gated/powered off; a gated Tegra
block is a **CBB-fabric abort**, not an open-bus read — the same wall class as JM5's `CPU_ON` RAS
fault, and it means no guarded-read pattern can probe gated blocks safely. The probe was removed
after one boot (it would kill every boot); the result comment stays at the call site.

**Implication for the USB arc (the Opus brief):** bring up the **tegra-bpmp IVC channel first**
(HSP doorbell + shared-memory ring to the BPMP), then `MRQ_CLK`/`MRQ_RESET` to enable + de-reset
the XUSB host partition (and the padctl), THEN re-probe `0x0361_0000` — only after that does the
"platform-attach the existing xHCI stack" plan (and the XUSB-firmware-load question) become
testable. Linux's `xhci-tegra` follows exactly this order. The BPMP shared-memory/doorbell bases
and MRQ ABI are in the L4T sources (`tegra-bpmp` bindings); budget one arc for the IVC channel +
clock/reset MRQs alone.

### JB1 result — the BPMP channel + XUSB ungate (✅ **METAL-CONFIRMED**), and the EC=0 phantom (open)

**Landed and metal-proven (2026-07-06, captures in `serial-orin-jx1.log`):**
- **JB1a**: the firmware DTB (BootInfo::dtb_addr) parsed on silicon by the hand-rolled bounded FDT
  walker (`fdt_tegra.rs`; the root node's EMPTY name cost one boot — path matchers must not emit
  a leading double slash). Geometry: `/bpmp mboxes[hsp, DB, master 19]`, shmem TX `0x4007_0000` /
  RX `0x4007_1000` (SYSRAM `sram@40000000` children), HSP @ `0x03c0_0000`.
- **JB1b**: the IVC command channel (`bpmp_tegra.rs`): HSP doorbell derived on-board from
  HSP_INT_DIMENSIONING (`dim=0x8a228` → db_base `0x3c90000`, BPMP doorbell index 3), queue index
  3, stride 256; the SYNC→ACK→ESTABLISHED handshake (first metal run found the peer already in
  SYNC and exposed a missing final arm — the acked→peer-ESTABLISHED transition — fixed);
  **`MRQ_PING err=0 reply=0xab5466 (want 0xab5466) → PASS`, twice** — the first UnaOS↔BPMP
  exchange on silicon.
- **JB1c**: XUSB host partition ungated over that channel — ids read off the DTB's `usb@3610000`
  node (8 clocks, 2 power domains; NOTE: the firmware DTB exposes **no `resets` prop** on that
  node — JB2 must check the padctl node and Linux's reset ordering); `MRQ_PG` ON (domains 12, 10)
  and `MRQ_CLK` enable (267, 269, 268, 275, 14, 272, 103, 14) all `err=0`; then the exact read
  that was **EL3-fatal in JX1** returned: **xHCI v1.20, CAPLENGTH 0x20, HCSPARAMS1 0x08000524
  (8 ports), USBCMD 0, USBSTS 0x11 (halted-but-decoding) → PASS.** The JB2 keyboard arc starts
  from a live controller.
- **Bootloader I-cache fix** (`bootloader/main.rs`): the loader previously jumped into a freshly
  written+relocated image with NO cache maintenance — stale I-cache lines of the previous build's
  code at the recycled load base are a real ARMv8 hazard (invisible in QEMU). Now: `dc cvau` the
  image to PoU, `dsb ish; ic iallu; dsb ish; isb`. Correct regardless of the phantom below.

**✅ RESOLVED — the EC=0 phantom = Cortex-A78AE erratum 1941500, unmitigated in NVIDIA's firmware
(root-caused + healed 2026-07-06, same session).** The chain, each link metal-verified: (1) the
EC0-probe printed the D-side word at the faulting ELR = the valid encoding (`0xa9454ff4`) while
the I-side raised UNDEFINED — a proven I/D divergence (CTR_EL0: DIC=0, IDC=1); (2) MIDR
`0x410fd421` = **A78AE r0p1**, inside erratum 1941500's affected range (≤ r0p1); (3)
CPUECTLR_EL1 reads `0xa000000b40543000` — **the documented workaround bit [8] is CLEAR** (TF-A's
A78AE workaround was historically inverted — `bic` for `orr` — and NVIDIA's BL31 is TF-A
lineage); (4) the bit is **EL3-gated**: an EL2 `msr` traps to an unhandled EL3 exception (BL31
crash dump; the JB1d write was disarmed to report-only after two boot-loop boots). Only an NVIDIA
firmware update can set the bit. **The OS-side mitigation (JB1e, `exceptions.rs`)**: on a sync
EC=0 whose D-side word reads back valid, `ic iallu; dsb ish; isb` and RETRY the instruction —
`__vec_sync` gained SAVE_FP/RESTORE_FP + an eret path (the requirement the frame-macro comment
always documented), bounded at 64 heals/boot, one counted serial line per heal, all other faults
print-and-halt unchanged. Verification boot: the full chain (ping PASS, XUSB ALIVE, EL1 landing,
CAPSTONE 6/6) ran clean. The JB1d evidence line (r0p1 + bit8=0) prints every boot as the standing
record for the NVIDIA upstream report.

**Heal proven in live fire + JB2a port survey (the session's closing boot):** the phantom struck
mid-CAPSTONE and the heal caught it — `heal #1: EC=0 at ELR=0x25e544d30 (D-side 0xf81f0ffe valid)
— ic iallu + retry` — and the boot ran to CAPSTONE COMPLETE. Same boot, the JB2a survey (pure
PORTSC reads on the ungated controller, no writes/reset) reported the plugged keyboard: **ports 6
and 7 CONNECTED, PORTSC=0x000202e1 (CCS=1, PLS=7 Polling, USB2)** — the JB2 enumeration arc's
starting evidence, delivered before a line of driver porting.

*(Historical dossier, superseded by the above:)*
three occurrences of a fault with **ESR exactly `0x2000000` (EC=0x00 "unknown reason", IL=1,
ISS=0), FAR=0**, at INNOCENT instructions (a stack `str` before a `bl`; an epilogue
`ldp x29,x30,[sp],#0x60`), at BOTH ELs (twice at EL2 in the JB1b window on one specific binary,
deterministic for that binary; once at EL1 mid-CAPSTONE task-teardown on the JB1c boot — which
otherwise passed all JB1c lines first). Survived the I-cache fix. The Part-C vectors now print
the ENTRY INDEX + SPSR (an async entry printing stale ESR would masquerade as sync — the EL1 hit
came through exceptions.rs which attributes SYNCHRONOUS natively). Candidate directions for the
follow-on: full GPR/SPSR dump at the fault; A/B the JB1c ungate vs CAPSTONE (the EL1 hit was the
first boot combining both — though the EL2 hits predate any ungate); `timer::LIVE=true` steering
sched down metal-only paths at EL1; a CBB/implementation-defined report masquerading as EC=0.
Every occurrence is deterministic per binary+flow, so one instrumented boot per hypothesis
decides. The JB1 deliverables above all completed BEFORE the EL1 hit and stand independently.

### JB2b — the xHCI platform attach + polled USB keyboard (QEMU-green, ⏳ METAL-PENDING)

JB2b attaches the repo's **existing, x86-metal-proven xHCI driver** (`drivers/xhci/`) to the XUSB
block JB1c ungated, at its raw MMIO base `0x0361_0000` — no PCIe, no MSI-X, fully polled — and
brings a USB keyboard to first light: enumeration at EL2 pre-drop, keystrokes decoded and printed
at EL1 by a scheduled task. The driver needed **no platform constructor at all**: its controller
takes one raw base address, and the whole PCIe layer (`PciScanner`, bus-master enable, MSI-X) was
always caller-side. The tegra attach (`arch/aarch64/xusb_tegra.rs::jb2b_attach`) replays the exact
`arch/aarch64/pci.rs` sequence — `xhci::init` (halt + HCRST + CNR) → `XhciController::new` →
rings → `init_interrupter` → `init_pointers` → `start()` — then pumps the polled enumeration
(`poll_events` + `service_hubs`/`service_hid_setproto`/`service_slot_disposal`/`service_enum`)
bounded to 60 s of CNTPCT, exiting when a keyboard's interrupt-IN read is armed
(`keyboard_state == 3`). The window is sized to the worst case, not the happy path: on Orin's
31.25 MHz counter `hw_wait_budget()` is ~4.8 s per bounded stage (double its ~60 MHz design
note), and a stalled co-device ahead of the keyboard in the serialized queue can burn a
~22 s retry ladder before the keyboard's port is even tried; the happy path exits in seconds.
On success, a cooperative kernel task (`jb2-kbd`,
`xusb_tegra::kbd_pump_body`) is spawned onto the boot core **before** the JM6 drop
(`poke_cpu` self-skips, so nothing latches at the GIC to greet EL1); `run_capstone_boot_core`'s
EL1 dispatch loop co-runs it with the CAPSTONE tasks, and it keeps running after they drain.

Design facts (each verified against Linux `xhci-tegra.c` / `tegra234.dtsi` / edk2-nvidia before
a line was written):
- **Firmware**: on Tegra234 the xHCI Falcon firmware is UEFI-resident (Linux's tegra234 soc data
  loads none; its IFR path only reads the running firmware's header). `USBCMD.HCRST` resets the
  xHC state machine, not the Falcon (separate reset domain) — the driver's standard init is
  exactly what Linux runs on t234.
- **DMA coherence**: `tegra234.dtsi` marks `usb@3610000` `dma-coherent` — XUSB snoops the CPU
  caches, so the driver's Normal-WB heap rings (identity-mapped: VA==PA on both tables) need no
  cache maintenance. Verify-don't-assume: `fdt_tegra::xusb_dma_coherent` probes the **live**
  firmware DTB for the prop and the boot prints the verdict before the attach.
- **Ordering (the two shared-driver edits, both invisible on x86)**: `dsb st` (aarch64-only)
  before the doorbell write in `ring_doorbell_asm` and before the Run/Stop write in `start()` —
  the pre-existing `fence(SeqCst)` lowers to `dmb ish`, which does NOT order Normal-memory TRB
  writes against a Device-nGnRE (outer-shareable) doorbell; `dsb st` is Linux's `__iowmb`. And a
  `fence(Acquire)` (`dmb ishld`) in `EventRing::pop` between the cycle-bit check and the full TRB
  read — loads from different TRB words may otherwise satisfy out of order (Linux's `rmb()`
  twin). x86 codegen is unchanged (cfg'd out / compiler-only).
- **padctl/PHY**: left exactly as UEFI programmed it (separate block + reset domain, not in the
  JB1c PG toggle; the JB2a CCS=1/PLS=Polling reads ARE that state working). The BAR2 firmware
  mailbox (SS clock-scaling requests) is interrupt-delivered and irrelevant to polled HS work.
- **EL3-fatal discipline**: the attach is gated on `jb1c_ungate_xusb`'s new ALIVE verdict
  (`main.rs` threads it as `xusb_alive`) plus its own pre-flight cap0 read — `0x0361_0000` is
  never touched on a boot whose ungate failed. Every new register class prints before first
  touch; every wait is budget-bounded, so the worst case (SMMU not in bypass ⇒ DMA silently
  dropped; signature = healthy PORTSC + command timeouts) is a few bounded timeouts, an honest
  topology dump, and the **unchanged** JM6b drop + CAPSTONE chain.
- **EL1 liveness**: the EL1 pump calls ONLY `poll_events` (event drain → HID decode →
  interrupt-IN re-arm) — never the `service_*` sync pumps, whose `crate::hlt()` would WFI with no
  wake source at EL1 (the drop disables the timer but `timer::LIVE` reads stale-true). Busy-poll
  + `yield_now`, never `sleep_ticks` (the boot-core drive loop drains no sleepers).

Expected metal serial (the attended-boot checklist): the unchanged JB1/JB2a chain, then
`:: tegra: JB2b — usb@3610000 dma-coherent: YES … ::` → `:: tegra: JB2b — attaching the shared
xHCI driver @0x3610000 … ::` → the driver's own init lines (`Controller Reset Complete`,
`Supported Protocol`, `scratchpad`, `Controller Started!`) → per-port enumeration stages →
`SET_PROTOCOL(boot) OK` → `:: tegra: JB2b — keyboard ARMED (slot S, root port P) -> PASS ::` →
`:: tegra: JB2b — EL1 keyboard pump task spawned (boot core) ::` → the unchanged JM6b drop +
EL1 landing → `:: tegra: JB2b — EL1 keyboard pump live (xHCI polled at EL1) ::` → CAPSTONE 6/6 →
then, per keystroke, `xHCI: KEY: 'h' …` + `:: tegra: JB2b — KEY 'h' ::`. If no keyboard arms:
`keyboard NOT armed within the window` + a topology dump, and the boot completes as JB1e did.

Adversarial review (7-lens workflow + per-finding refutation pass): 0 must-fix; both should-fix
findings FIXED in-arc — (1) the pump window was 20 s but the worst-case stalled-co-device retry
ladder computes to ~22 s on Orin's clock → widened to 60 s; (2) the JB1e heal's serial print
hard-locked `SERIAL_PORT` from fault context — a phantom striking mid-`_print` would have
spin-deadlocked the very heal that was about to fix it → the heal line now `try_lock`s (skips
the line, never the heal, if the fault interrupted a print). Two accepted-and-noted nits:
the xHCI extended-capability walk trusts hardware-provided next-pointers (could in principle
chase garbage outside the ungated block — well-formed on this silicon, UEFI walks the same list
every boot; a range clamp is deliberate non-creep for this arc), and the new `dsb st` barriers
are aarch64-wide (virt/Pi metal included), a strictly conservative strengthening.

Gate results (2026-07-06, re-run after the review fixes): `./arroyo check` + `UNAOS_TEGRA=1
./arroyo check` green; x86 `test` MISSION SUCCESS; virt GICv2 `test-arm` full USB suite green;
virt GICv3 `test-arm` JC3 EL1-drop + CAPSTONE 6/6; Pi `kernel8` builds + `kernel8-test` full
battery (M6*, U4, U5, CAPSTONE) green; `esp-jetson` links. NOTE: virt `VBAR_EL1` moved from
round 10's `0x7c38c000` — the barrier instructions grew the aarch64 image and shifted the link
layout; the vector base is still 2 KiB-aligned and unshifted-in-the-bug-sense, and the whole
CAPSTONE chain is green at the new address (the current value prints in the run's own
`exception vectors installed` line). QEMU models no Tegra — **the verdict is the next
Peter-attended metal boot.**

### JB2b — the attended metal verdict (2026-07-06): driver attach CONFIRMED, enumeration blocked by a firmware regression

Two attended Orin boots (SD-in-USB-reader boot media; the same keyboard NVIDIA UEFI had just
enumerated as "Generic Usb Keyboard" on the shell `devices` list). **Both booted the JB2b binary
clean through the entire software chain:**

- **JB1 replays deterministically on silicon**: MRQ_PING PASS, XUSB ungate all `err=0`, XUSB
  ALIVE `xHCI v1.20`, zero erratum-1941500 heals fired.
- **JB2b's driver attach is metal-proven**: `dma-coherent: YES` from the live DTB, then the
  shared x86 driver ran on non-PCIe silicon for the first time — `Controller Reset Complete`,
  **both** protocol banks decoded (`USB 3.1 ports 1..4`, `USB 2.0 ports 5..8`), interrupter +
  rings programmed, scratchpad (3 buffers) allocated, `Controller Started!`.
- **The honest-failure path worked exactly as designed**: no keyboard armed in the 60 s window →
  full 8-port topology dump → the **unchanged** JM6b EL2→EL1 drop → EL1 landing → **CAPSTONE 6/6**.
  The boot completed as JB1e did, precisely as the JB2b brief anticipated for the no-keyboard case.

**But every one of the 8 root ports read `PORTSC=0x000002a0` (CCS=0, PP=1, PLS=RxDetect) from the
first pre-reset survey read, USBSTS.PCD never set, and the keyboard LED stayed dark** — physically
confirmed (no LED, and an unplug/replug into a *different* port during the live window still
produced zero port activity). The bus was electrically silent the instant our kernel took over.

**Root cause (4-agent research pass, high confidence — see the JB2c brief for the full dossier):
a NVIDIA firmware update between the JB2a test and this one.** JB2a saw ports 6 & 7 CONNECTED with
`USBSTS=0x11` (controller left live, port-change pending) on the older firmware. The updated
firmware (JetPack 6.0 GA / L4T r36.3+, edk2-nvidia "hide device resources at uefi exit") runs a
more aggressive `ExitBootServices` teardown on the Device-Tree boot path: it **power-gates the
XUSB partition and de-programs the padctl USB pads**. Our kernel's JB1c re-ungates the *controller*
(so the xHCI MMIO decodes and `Controller Started!` succeeds), but **nothing re-programs the
padctl pads** — they sit at reset defaults (powered down), so no root port ever leaves RxDetect,
CCS never asserts, and the downstream RTS5420 hub (which fans out the 4 physical Type-A ports)
never trains or powers its ports. `USBSTS=0x11`(old)→`0x01`(new) is the fingerprint.

This is **not** a JB2b bug and **not** a VBUS-GPIO problem — the P3768 devkit's 5V rail is
hardwired `regulator-always-on` with no GPIO enable, so the dark LED is a downstream *symptom* of
the un-trained pad, not a missing GPIO write. JB2b's design note "padctl/PHY: left exactly as UEFI
programmed it" was a correct bet on the old firmware and lost to the update. **The fix is a new arc,
JB2c** (below): re-program the padctl USB2 pad power-on sequence at `0x3520000` (pad n=1). padctl is
always-powered (outside the PG toggle) and already in the GiB-0 device map, so it is *not* a new
EL3-fatal MMIO class like JX1 — reads and writes there are safe on this ungated block.

Captured: `target/serial-orin-jb2b-1.log` (both boots + the UEFI shell `devices`/`map` that proves
the keyboard was live pre-handoff).

### JB2c brief — re-program the padctl USB2 pads (the enumeration fix)

Scoped from the JB2b metal verdict + the 4-agent research pass (2026-07-06). **One arc; do not
stack on unreviewed JB2b.** Lane: `arch/aarch64` tegra files (`xusb_tegra.rs` — revise the
"never touch padctl" directive at its head; `bpmp_tegra.rs` — add `TEGRA234_CLK_USB2_TRK` enable
+ the survey; a new padctl helper), this doc.

**Step 0 (this arc's first boot — read-only confirm, cheapest fork).** After JB1c ALIVE, dump
padctl read-only next to the PORTSC survey: `USB2_PAD_MUX` (0x3520004), `USB2_PORT_CAP` (0x3520008),
`OTG_PAD1_CTL0` (0x35200C8), `OTG_PAD1_CTL1` (0x35200CC). **Prediction that confirms the root
cause**: `OTG_PAD1_CTL0.PD` (bit26) and/or `PD_ZI` (bit29) *set*, and `PORT_CAP` for port 1 *not*
HOST(0x1) — i.e. pads at reset defaults. If instead the pads read already-programmed yet PORTSC is
still 0x2a0, the cause shifts to VBUS/rail or the NISO1 SMMU and this arc is the wrong fix — so this
one read-only boot forks the whole decision. (padctl is always-powered; these reads cannot EL3-fault.)

**Step 0 RESULT — CONFIRMED on silicon (2026-07-06, `target/serial-orin-jb2c-probe-CONFIRM.log`).**
A read-only probe (temporarily added at the end of `bpmp_tegra.rs::jb1c_ungate_xusb`, after the
JB2a survey; run on two power-cycles, captured, then **reverted to keep the JB2b arc clean at
`5fc51fe`** — JB2c re-adds it as its first writes, or skips it since the answer is now known) read
padctl cleanly — no EL3 fault, proving the block is safe to touch — and the values (identical across
both boots) nail the root cause and *refine* the fix:
```
USB2_PAD_MUX=0x00000055   USB2_PORT_CAP=0x00000111
OTG_PAD0 CTL0=0x26cc88d1  OTG_PAD1 CTL0=0x26cc88d0  OTG_PAD2 CTL0=0x26cc88d1  OTG_PAD3 CTL0=0x26cc88e0
   (all four: PD b26=1, PD_ZI b29=1, TERM_SEL b25=1;  CTL1 PD_DR b2=1)
BIAS_PAD_CTL0=0x060e0b38 (BIAS_PAD_PD b11=1)   BIAS_PAD_CTL1=0x0451e8df (PD_TRK b26=1)
```
- **Every pad power-down bit is SET**: all 4 USB2 OTG pads powered down (PD+PD_ZI+PD_DR) *and* the
  shared bias pad powered down (BIAS_PAD_PD + PD_TRK). This is the reset/torn-down state → no port
  trains → CCS never asserts. Root cause proven, not inferred.
- **Refinement vs the predicted sequence**: `PAD_MUX=0x55` = XUSB routing already set for all 4 ports
  (2-bit field per port, 0b01=XUSB); `PORT_CAP=0x111` = ports 0/1/2 already HOST (2-bit field at n*4,
  0b01=HOST), port 3 disabled. **The firmware left routing + capability intact and ONLY powered the
  pads down.** So Step-1 sub-steps 2 (`PAD_MUX`) and 3 (`PORT_CAP`) are idempotent no-ops on this
  silicon; the load-bearing fix is the **pad power-up**: clear PD/PD_ZI (CTL0) + PD_DR (CTL1) on the
  HOST pads, and the bias-pad power-up + tracking (steps E–H). Program the HOST-capable pads (0,1,2 —
  the hub upstream is pad 1 per Linux, but powering all three HOST pads covers whichever physical
  connector the device lands on). Leave pad 3 (disabled) alone.
- **De-risks the JB2c writes**: same always-powered block the probe read without fault, so the
  power-up writes are not a new EL3-fatal class.

**Step 1 (the fix).** Program pad n=1 (the hub upstream), all offsets from `P=0x3520000`, sequence
verbatim from Linux `drivers/phy/tegra/xusb-tegra186.c` (`tegra234_xusb_padctl_soc`):
1. Enable `TEGRA234_CLK_USB2_TRK` via BPMP MRQ_CLK (bias-pad tracking clock).
2. `PAD_MUX` (P+0x004): set port-1 field to XUSB (`0x1 << 2`).
3. `PORT_CAP` (P+0x008): set port-1 cap to HOST (`0x1 << 4`).
4. `OTG_PAD1_CTL0` (P+0x0C8): clear `PD_ZI` (bit29), set `TERM_SEL` (bit25), `HS_CURR_LEVEL`=0 ok
   for first light (fuse-cal is a later refinement).
5. `OTG_PAD1_CTL1` (P+0x0CC): clear `TERM_RANGE_ADJ` (bits[6:3]) + `RPD_CTRL` (bits[30:26]).
6. `BIAS_PAD_CTL1` (P+0x288): `TRK_START_TIMER`=0x1e (bits[18:12]), `TRK_DONE_RESET_TIMER`=0x0a
   (bits[25:19]).
7. `BIAS_PAD_CTL0` (P+0x284): clear `BIAS_PAD_PD` (bit11), `HS_DISCON_LEVEL`=0x7 (bits[5:3]);
   udelay(1).
8. Run tracking: clear `USB2_PD_TRK` (P+0x288 bit26); poll `TRK_COMPLETED` (bit31) with a ~100 µs
   budget (proceed on timeout); write `TRK_COMPLETED` back; clear `CYA_TRK_CODE_UPDATE_ON_IDLE`
   (P+0x28C bit31); udelay(2).
9. The two clears that light the port: `OTG_PAD1_CTL0` clear `USB2_OTG_PD` (bit26);
   `OTG_PAD1_CTL1` clear `USB2_OTG_PD_DR` (bit2).
10. **VBUS: do nothing** — `vdd_5v0_sys`/`vdd_1v1_hub` are always-on; **do NOT** set `VBUS_OVERRIDE`
    (P+0x360, a device-mode fake, wrong for a host port); **do NOT** assert `RESET_XUSB_PADCTL`
    (would wipe all padctl state).

Then re-run the JB2b survey: CCS should assert + PLS advance out of RxDetect on plug, and the
existing enumeration pump takes over → keyboard first light at EL1.

**STOP tripwire (unchanged from JB2b):** if, after the pads come up, PORTSC goes healthy (CCS=1)
but enumeration times out, that's the NISO1 SMMU `GBPA=ABORT` DMA-drop signature — an honest STOP
report and a *different* arc, not a padctl bug. **Zero-code alternative Peter can try meanwhile:**
roll back to the pre-update firmware slot (restores the old always-on handoff); no Jetson UEFI
menu USB/XHCI toggle exists.

### JB2c — landed + ✅ METAL: pads powered up (CCS=1), enumeration blocked by the predicted SMMU DMA-drop (2026-07-06)

Implemented 2026-07-06 as `xusb_tegra::jb2c_padctl_powerup(chan)` (the padctl MMIO) + a one-line
`bpmp_tegra::jb2c_usb2_trk_clk(chan)` (step 1, the tracking clock over the proven JB1 BPMP channel),
called from `main.rs` inside the `chan` scope right after `jb1c_ungate_xusb` sets `xusb_alive` —
**pre-drop at EL2, before the JB2b attach surveys the ports** (the JM6b drop terminus is untouched).
Every offset/bit was re-verified against live mainline Linux `drivers/phy/tegra/xusb-tegra186.c`
(`tegra186_utmi_{bias_,}pad_power_on`, tegra234 SoC data) 2026-07-06 and cross-checked bit-for-bit
against the Step-0 silicon readback — which confirmed *every* target value the firmware left
pre-power-down (`TRK_START_TIMER` already `0x1e`, `TRK_DONE_RESET_TIMER` already `0x0a`,
`HS_DISCON_LEVEL` already `0x7`, `PD2`=0, HS_CURR_LEVEL a real fuse value) — so the sequence is
idempotent on the config fields and load-bearing only on the power-down bits.

**★ One constant correction the verification caught:** `TEGRA234_CLK_USB2_TRK = 165`
(dt-bindings/clock/tegra234-clock.h line 323, `165U`) — an early draft eyeballed `349`, which is
wrong. Corroborated by the JB0 PWM3 clk=107 / reset=70 IDs reading cleanly out of the same headers.

Sequence (base `P = 0x3520000`; HOST pads 0/1/2, pad 3 disabled left alone; VBUS untouched):
1. BPMP `MRQ_CLK` enable `CLK_USB2_TRK` (165).
2–3. `PAD_MUX`(+0x004)→XUSB / `PORT_CAP`(+0x008)→HOST, RMW — idempotent no-ops (already `0x55`/`0x111`).
4–5. per-pad `OTG_PADx_CTL0`(0x88+x·0x40): clear `PD_ZI`(b29), set `TERM_SEL`(b25) [HS_CURR_LEVEL
   left = the firmware's resident fuse value, better than the dossier's "0 ok"]; `OTG_PADx_CTL1`
   (0x8C+x·0x40): clear `TERM_RANGE_ADJ`[6:3] + `RPD_CTRL`[30:26].
6–7. `BIAS_PAD_CTL1`(0x288): `TRK_START_TIMER`=0x1e, `TRK_DONE_RESET_TIMER`=0x0a; `BIAS_PAD_CTL0`
   (0x284): clear `BIAS_PAD_PD`(b11), `HS_DISCON_LEVEL`=0x7 [HS_SQUELCH left as firmware set it];
   `udelay(1)`.
8. `BIAS_PAD_CTL1` clear `USB2_PD_TRK`(b26) → start tracking; poll `TRK_COMPLETED`(b31) ~200 µs
   (warn-only, proceed on timeout); **W1C** it (write 1 to b31); `BIAS_PAD_CTL2`(0x28C) clear
   `CYA_TRK_CODE_UPDATE_ON_IDLE`(b31) [tegra234 `trk_hw_mode=false` → `USB2_TRK_HW_MODE` b0 stays 0];
   `udelay(2)`.
9. per-pad clear `USB2_OTG_PD`(b26, CTL0) + `USB2_OTG_PD_DR`(b2, CTL1) — the two clears that light
   the port.
10. VBUS: nothing (rails always-on; never `VBUS_OVERRIDE`, never `RESET_XUSB_PADCTL`).

All writes are **read-modify-write**, so the firmware's resident per-die fuse calibration survives in
the fields the sequence doesn't name. **Two deliberate parity deltas vs mainline, both non-blocking
for first light** (confirmed by the reconciliation pass): (a) Linux disables the trk clock after
tracking — we leave it on (harmless once `TRK_COMPLETED` is W1C'd; one fewer MRQ on the scarce
attended boot; avoids an unverified `CMD_CLK_DISABLE`); (b) Linux programs `HS_SQUELCH_LEVEL` from a
fuse read — we preserve the firmware's value (soft; affects HS receiver margin, not whether the pad
powers up). If first light fails *specifically* on signal integrity, folding in the fuse read (via
the FUSE `USB_CALIB` register) is the refinement — but the pads powering up does not depend on it.

**★ METAL RESULT (Peter-attended, 2026-07-06, capture `target/serial-orin-jb2c-metal.log`).** The
padctl bring-up ran clean on Orin silicon and **fixed the pad-teardown regression — the pads power up
and the ports train**, which is exactly what JB2c set out to do:
```
:: tegra: JB0 — fan ON (~40% duty): CSR<-0x80660000 (readback 0x80660000) -> PASS ::   (JB0 reconfirmed)
:: tegra: JB1c — XUSB ALIVE: xHCI v1.20 ... USBSTS=0x00000001 -> PASS ::
:: tegra: JB2c — USB2_TRK clk 165 enable -> err=0 ::                                    (the 349->165 fix, err=0)
:: tegra: JB2c — padctl @0x3520000 pad power-up (pads 0/1/2); pre PAD_MUX=0x55 PORT_CAP=0x111 ::
:: tegra: JB2c — bias pad up, tracking COMPLETED (BIAS_CTL0=0x060e0338 CTL1=0x0451e8df) :: (PD b11 cleared, tracking one-shot completed — no timeout)
:: tegra: JB2c — pad 0 up: CTL0=0x02cc88d1 CTL1=0x00101000 (PD/PD_ZI/PD_DR -> 0) ::      (0x26cc88d1 -> 0x02cc88d1: PD b26 + PD_ZI b29 cleared, TERM_SEL + HS_CURR_LEVEL preserved)
:: tegra: JB2c — pad 1 up: CTL0=0x02cc88d0 ... ::  pad 2 up: CTL0=0x02cc88d1 ...
:: tegra: JB2c — padctl USB2 pad power-up done -> PASS ::
```
**No EL3 fault** on any padctl write (Step-0's "always-powered, safe to write" held). Then the JB2b
survey showed the **dead ports come alive**: `port 6 [usb2] 0x00000e03 CCS=1 PED=1 PLS=0(U0) sp=3(HS)`
and `port 7 [usb2] 0x00000603 CCS=1 PED=1 PLS=0(U0) sp=1(FS)` — both were the dead `0x000002a0`
(CCS=0, RxDetect) before JB2c. Devices **connect, reset, and train to U0.** JB0 fan reconfirmed; boot
finished clean (JM6b drop → EL1 → CAPSTONE 6/6).

**★ …but enumeration is blocked one layer deeper — the predicted STOP tripwire fired.** With the pads
healthy (CCS=1), every port stalls at `ENABLE_SLOT` with **`watchdog-timeout, code 0`** (no completion
event), and the driver logs **`reset change latched but no event was delivered; polling fallback`** on
every port reset. Across the whole 60 s window: **0 command-completion events, 0 transfer events, 6
"no event delivered" fallbacks.** The controller runs and drives the ports (all MMIO / link-internal —
no system-memory DMA), but **cannot write a single event or completion into the command/event rings in
RAM.** That is a total controller→memory DMA-write failure = **exactly the NISO1 SMMU `GBPA=ABORT`
DMA-drop signature this dossier predicted** (UEFI left the XUSB stream-id's SMMU translation as
ABORT/stale, so the controller's ring DMA is dropped). It is **NOT a padctl bug and NOT a JB2c bug** —
JB2c is a metal success at the pad layer. The same shared xHCI driver enumerates fully on x86 + QEMU
virt, so the ring programming is correct; only the Tegra DMA path is dead.

**⇒ NEXT ARC (fresh session, don't stack): the XUSB SMMU/DMA path** — program the NISO1 SMMU (or
verify/relax `GBPA`, install a bypass/identity stream-table entry for the XUSB stream-id) so the
controller's ring DMA lands. The `dma-coherent` DTB prop was honored at attach; the failure is the
translate/abort stage, above coherency. Differential for that arc to rule out: (1) SMMU GBPA=ABORT /
missing STE for the XUSB SID (leading hypothesis); (2) an IOVA≠PA offset the SMMU imposes vs the raw
PAs we hand the controller. **Zero-code alternative Peter can try meanwhile:** roll back to the
pre-update firmware slot — the old always-on handoff left both the pads *and* the DMA path programmed,
which is how JB2a saw ports CONNECTED and (per the JB2b verdict) enumeration further along.

**Gate (2026-07-06):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches; virt
GICv3 `test-arm` JC3 drop → CAPSTONE 6/6 (VBAR_EL1=0x7c389800, shifted by JB2b's binary growth, not
this arc); Pi `kernel8-test` all M6/U4/U5 verdicts + CAPSTONE 6/6; x86 `test` MISSION SUCCESS;
`esp-jetson` links (kernel.elf 220,584 B — healthy, not the ~355 KB corrupt-bloat signature); metal
boot as above. The whole diff is inside `#[cfg(feature = "tegra")]` code (`bpmp_tegra.rs`,
`xusb_tegra.rs`, and the `tegra_early_stop` hunk in `main.rs`), so **non-tegra binaries are
byte-identical by construction** (the QEMU logs are unchanged).

### JB3 (probe half) — the NISO1 SMMU is a dual MMU-500, and the probe reads how the XUSB stream dies (2026-07-07)

**Phase-0 research verdict (Campaign 2; every claim verify-on-device at the probe boot).** The
JB2c dossier's "GBPA/STE" language assumed SMMUv3 — the silicon says otherwise. Mainline
`tegra234.dtsi` (corroborated for L4T r36): `usb@3610000 { iommus = <&smmu_niso1
TEGRA234_SID_XUSB_HOST>; }` with `TEGRA234_SID_XUSB_HOST = 0x0e` (`dt-bindings/memory/
tegra234-mc.h`), and **`smmu_niso1` is `"nvidia,tegra234-smmu", "nvidia,smmu-500"` — a dual ARM
MMU-500 (SMMUv2)** at `0x0800_0000` + `0x0700_0000` (two fabric-interleaved instances, the
Tegra194 pattern; Linux broadcasts writes to both). Both bases sit in the GiB-0 Device block
`mmu_tegra` already maps — no new mapping. So the v3 plan translates to v2 reality:
`sCR0.CLIENTPD` (global bypass), `sCR0.USFCFG` (unmatched stream → fault vs bypass), and
`SMR[n]`/`S2CR[n]` stream matching. The board's own MB2 log (`serial-orin-jb2c-metal.log`)
shows `Program NV master stream id` → `SMMU external bypass disable` → `SMMU init` at t≈0.18 s —
the boot chain configures this block, UEFI's USB boot DMA then works through it, and the
ExitBootServices teardown strands us one layer below JB2c's pads.

**The probe (read-only, `smmu_tegra::jb3_probe` + `jb3_faults`, wired around the JB2b attach in
`tegra_early_stop`).** `fdt_tegra::xusb_iommu` resolves the LIVE firmware DTB's `iommus`
(phandle → SMMU node path, `reg` bases, bounded-ASCII `compatible`, the SID) with a
researched-values fallback that says so. Pre-attach, per instance: `sCR0` (CLIENTPD/USFCFG/
EXIDENABLE decoded), `IDR0/1/2/7`, the fault set, then every VALID `SMR[n]`+`S2CR[n]` with an
explicit `*MATCHES-XUSB*` verdict (`(sid ^ ID) & ~MASK == 0`). Post-attach (after the
ENABLE_SLOT watchdogs): `sGFSR`/`sGFAR`/`sGFSYNR0/1` — **the silicon names the faulting
StreamID itself.** No writes this boot (JX1 discipline: announce each instance before first
touch; GFSR is not even W1C'd — boot 2 owns clearing).

**The differential the dump settles → the boot-2 fix ladder:**
1. USFCFG=1 + no SMR matches 0x0e → unmatched-stream abort ⇒ claim a free SMR (VALID, ID=0x0e,
   MASK=0) + `S2CR.TYPE=bypass`, both instances (preferred over clearing USFCFG, which widens
   every unmatched stream).
2. An SMR matches with `S2CR.TYPE=translate` → UEFI's translation context, page tables dead
   since ExitBootServices ⇒ flip that S2CR to bypass (both instances).
3. Match with `TYPE=fault` → explicit kill ⇒ same flip.
4. CLIENTPD=1 or everything permissive → the drop is NOT this SMMU (differential moves to the
   MC-level bypass kill / IOVA≠PA) — an honest STOP, not a guess.
   Residual risk named up front: if the MB2 "external bypass disable" is an MC-side abort of
   ALL non-translated traffic, the bypass fixes (1–3) won't land and the arc needs a real
   identity translation context — that outcome would show as: probe fix applied cleanly, GFSR
   silent, yet ENABLE_SLOT still watchdogs.

Gate (probe milestone): `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches;
clean-build `esp-jetson` links `kernel.elf` = 227,752 B (healthy band; the growth is this
probe); all changes `tegra`-gated ⇒ non-tegra binaries byte-identical by construction. Metal
next: boot 1 = this read-only dump, Peter-attended.

### JB3 — LANDED 2026-07-07 (12-boot Peter-attended bench day): FIVE torn-down layers found + restored; root cause pinned = the XUSB Falcon is halted/locked by the EBS teardown

**The single biggest finding: the JB2c dossier's "one SMMU register" model was wrong — the
JetPack-6 ExitBootServices teardown tears down the ENTIRE controller-to-memory path, layer by
layer.** Each boot named the next layer (the probe design made the silicon self-diagnosing:
USFCFG=1 turned silent drops into logged fault syndromes with stream IDs). All restorations are
in `tegra_early_stop`, in order, `tegra`-gated. Capture: `~/serial-orin-jb3-probe.log`.

| Boot | Found | Restored |
|---|---|---|
| 1 | v2 SMMU pair (dual MMU-500 — NOT v3; DTB-confirmed sid=0xe → `iommu@8000000`): `CLIENTPD=1`, 0 SMRs, 0 faults — client port SHUT, silent swallow | read-only probe |
| 2 | NS writes take; USF fault names **sid `0x80e`** (event-ring writes; GFAR = our ring) | client port on + USFCFG=1 + SMR exact-0xe |
| 4 | cmd-ring reads emit **`0xc0e`**, inst1 sees **`0x100e`** — per-class SID decorations | SMR mask bit 11 |
| 5 | v2 pair fully clean, DMA still dead ⇒ killer downstream | SMR MASK=0x7f00 (low byte 0x0e = XUSB only) |
| 6 | census: NO SMMUv3 exists in the firmware DTB (3× MMU-500 only); MC err regs static | discrimination only |
| 7 | identity S1 translation clean (CB0: const 4K L1, 512×1GiB, WBWA+ISH, T0SZ=25) — still dead | S2CR translate → CB0 |
| 8 | `dc civac` experiment: **event ring truly empty in DRAM** — coherency ruled OUT | (experiment, shared driver, tegra-gated) |
| 9 | **MC stream-ID overrides ALL FOUR = 0** (EBS-cleared; Linux reprograms every boot) | HOSTR/HOSTW ← 0xe (rb ✓) |
| 10 | **FPCI wrapper wiped**: CFG_1 io/mem/busmaster = 0, BAR0 = 0xc | CFG_1 ← 0x7, BAR0 restored (field is 128K-granular) |
| 11 | **BAR2 wiped too**; ARU IFRDMA/STREAMID_FIELD = 0 (SID field refuses NS writes); mailbox HW alive (owner claim takes) but **firmware never ACKs** MSG_ENABLED | CFG_7 ← 0x3650000 |
| 12 | **Falcon CPUCTL/BOOTVEC read 0xffffffff via CSB** (dead window / lockdown) while the FW-header ioctl returns sane data (fw resident, codesize 0xc85f) — restart write has no effect | — |

**Verdict: every fabric layer (SMMU, MC SID, FPCI, ARU routing) is restored and verified
fault-free; the xHC command engine itself — the Falcon microcontroller — is halted and locked
against NS revival.** Ports train (link HW is autonomous); nothing DMAs because the engine that
would do it is not running. Honest STOP per the brief ("a probe day that pins the root cause is
a landable arc" — this pinned it five layers deeper than the dossier's hypothesis).

**Next (JB4, Fable/Peter-led):** (a) Peter's zero-code lever first — the pre-update firmware
slot (its gentler EBS exit leaves the Falcon running; all of JB3's restorations remain in the
boot chain and are still required/valid); (b) else Falcon revival: MRQ_RESET the XUSB
partition + falcon cold-start + firmware reload from the resident image (research arc: t234 fw
carveout, CSB lockdown semantics, possibly EL3/BPMP-mediated). The five restorations are
prerequisites either way — none of this work is wasted.

Gate (arc close): `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches; every
QEMU suite unaffected (all changes `tegra`-gated ⇒ non-tegra byte-identical by construction);
clean `esp-jetson` healthy at each boot (final 243,248 B); 12 attended metal boots as above.

### JB4-prep — the Falcon revival dossier (OFFLINE: research + compile-gated code + the bench plan; the attended bench follows)

**Scope.** JB3 pinned the root cause: every fabric layer restored + fault-free, the XUSB **Falcon**
(the xHC command engine) halted/locked — CSB `CPUCTL`/`BOOTVEC` read `0xffffffff`, firmware resident
(`codesize 0xc85f`), the mailbox unACKed. This arc is **strictly offline** — research + dormant
revival code + a bench plan — no metal, no flashing, no serial. It answers the four unknowns from
primary sources, ships a compile-gated `jb4_falcon_revive()` behind `JB4_ENABLE = false`, and lays
out a boot-by-boot bench (cheapest fork first). The Peter-attended bench (JB4 proper) runs it later.

**The four unknowns — answered (per-claim confidence + sources).**

1. **Why is the CSB window dead (`0xffffffff`)?**
   - *The BAR2 CSB aperture UnaOS uses is CORRECT — not a wrong-register bug.* **[HIGH]** Mainline
     `drivers/usb/host/xhci-tegra.c` `tegra234_ops` routes CSB through **BAR2** (`.csb_reg_readl =
     bar2_csb_readl`): page-select `XUSB_BAR2_ARU_C11_CSBRANGE = 0x9c`, data base
     `XUSB_BAR2_CSB_BASE_ADDR = 0x2000` — byte-for-byte what `jb3_falcon`/`csb_r` use, and the same
     BAR2 the FW-header ioctl (`0x1000`→`0x1c`) and mailbox (`0x004..0x010`) read *successfully*. So
     the Falcon core behind the CSB bus is simply not answering; the wrapper/ARU around it is fine.
   - *A "missing Falcon clock/reset the DTB lists but JB1c skipped" is ruled out.* **[HIGH]**
     `tegra234.dtsi` `usb@3610000 { clocks = … }` already contains `TEGRA234_CLK_XUSB_FALCON` (269,
     "xusb_falcon_src") and `TEGRA234_CLK_XUSB_CORE_HOST` (267, "xusb_host"), both of which JB1c
     enables (they are early in the list, inside the 8-slot cap); the node has **no `resets`
     property** (reset is folded into `power-domains = XUSBC(12), XUSBA(10)`, which JB1c powers ON).
     So the Falcon is already clocked *and* powered when the CSB reads all-ones.
   - *Leading explanation (verify-confirmed): the Falcon CORE is halted / not executing, so its
     internal Config-Space-Bus slave floats all-ones — while the ARU wrapper (mailbox, FW-header
     ioctl) outside the core keeps answering.* **[HIGH]** The adversarial pass REFUTED both the
     "missing Falcon clock" and the "wrong CSB routing" hypotheses (clock 269 is already enabled by
     JB1c; the routing is byte-for-byte mainline). The EBS teardown left the core halted; whether a
     power-cycle re-runs its on-chip self-boot is the central bench question (unknowns 2–4).
   - *edk2-nvidia teardown mechanism: the device-discovery framework's ExitBootServices handler,
     NOT `PcieControllerDxe`.* **[MEDIUM]** A candidate — `PcieControllerDxe.OnExitBootServices`,
     which toggles PCIe `PERST#` (`XTL_RC_MGMT_PERST_CONTROL_PERST_O_N`) on nodes with the
     `nvidia,uefi-exit-reset` DTB property — was VERIFIED against source and **ruled out**: that
     driver "manages only PCIe root-complex controllers, not XUSB/USB" (`controller@141xxxxx`,
     NVMe/M.2). The Tegra234 XUSB host is a standalone BPMP-power-gated block whose "FPCI" is an
     *internal fake-PCI* space — not on the system PCIe root complex — so a root-port `PERST#` never
     reaches it (and the observed teardown is clocks/SMMU/MC-SID/FPCI/ARU/Falcon, not a `PERST#`
     pulse). The real teardown is the edk2-nvidia **device-discovery driver framework**: at
     ExitBootServices it undoes each managed non-discoverable device's `AutoEnableClocks` /
     `AutoResetModule` bring-up — the SAME mechanism this repo's JB0 (fan PWM clock+reset) and JB2c
     (USB2 pads) dossiers already pinned, here extended to the XUSB Falcon. This also explains why
     JB1c's clock+power re-enable does not revive it: re-applying a clock does not restart a Falcon
     CPU that stopped when its clock was pulled — only a power-domain cycle re-runs the boot-ROM/IFR
     self-boot (unknown 2). (Verified 2026-07-07 against `PcieControllerDxe.c`; the exact
     device-discovery source file was not pinned, but the mechanism is corroborated by JB0/JB2c.)

2. **The full reset path — would an `MRQ_RESET` assert/deassert clear the lockdown, and what does it
   wipe?**
   - *There is no separate XUSB-host/Falcon reset id on t234.* **[HIGH]**
     `dt-bindings/reset/tegra234-reset.h` exposes only `TEGRA234_RESET_XUSB_PADCTL` (114) and the
     `PEX_USB_UPHY_*` lane resets (146–162); `usb@3610000` carries no `resets`. On t234 the
     host/SS/Falcon reset is owned by the **power domain** (`MRQ_PG`) — Linux acquires the
     `xusb_host`/`xusb_ss` reset controls only when power-domains are *absent*.
   - *So the only Falcon-reset lever is a power-domain cycle (`MRQ_PG` OFF→ON) — the revival path.*
     **[HIGH mechanism / UNCERTAIN outcome]** A partition power-cycle resets the Falcon and clears
     its *volatile* IMEM, but the firmware **image** persists in the DRAM carveout — so on power-up
     the Falcon boot-ROM re-runs its carveout→IMEM self-boot (the Linux ELPG-resume mechanism:
     power-cycle, then wait `USBSTS.CNR`). It is NOT a one-way door — but whether that self-boot
     actually runs post-EBS on bare metal is the open question the verify pass rated **UNCERTAIN**
     (MB2 is gone at runtime, so no software reload; it rides entirely on the Falcon's boot-ROM).

3. **Firmware reload — where does the image live, and what is the t234 load path if IMEM is lost?**
   - *On t234 the OS does NOT — and cannot, non-secure — reload the xusb firmware.* **[HIGH]**
     `tegra234_soc.firmware = NULL`. `tegra_xusb_load_firmware()` branches
     `if (!soc->firmware) → tegra_xusb_init_ifr_firmware()`, which only **waits for the Falcon and
     reads the timestamp** — it loads no binary. The firmware is loaded by the bootloader (IFR,
     in-field-recovery firmware mode). The older ROM-loader DMA path (`tegra_xusb_load_firmware_rom`:
     `XUSB_CSB_MP_ILOAD_*` + `L2IMEMOP` DMA from a firmware buffer) is **not used on t234**.
   - *The Falcon AUTO-BOOTS its resident image; the OS just waits for `USBSTS.CNR` to clear.*
     **[HIGH]** `tegra_xusb_init_ifr_firmware()` polls xHCI `USBSTS.CNR` (up to 200 ms) for the
     Falcon to self-boot — it writes no CSB. The firmware image lives in the **CARVEOUT_XUSB DRAM**
     region MB2 authenticated at cold boot (persistent — do NOT read it out-of-band, it MC-RAS-
     faults); Falcon IMEM is volatile. So "no NS reload" does NOT mean "strand": the image survives
     in DRAM, and a clean power-up re-runs the Falcon boot-ROM's carveout→IMEM self-boot. The manual
     CSB `BOOTVEC`+`STARTCPU` restart is the WRONG path for t234; the real re-init lever is to make
     the Falcon re-run that self-boot — a power-domain cycle (unknown 2) or Peter's firmware-slot
     rollback (boot 0). Success is measured by `USBSTS.CNR` clearing, never by a CSB read.
   - *The old ROM-loader NS reload (`tegra_xusb_load_firmware_rom`: `ILOAD`/`L2IMEMOP` DMA) is
     unavailable on t234.* **[HIGH, verify-REFUTED as a lever]** It exists only for chips WITH
     `.firmware`, and every step rides the (dead) CSB window — so it can neither run nor is it the
     t234 mechanism. Not implemented.

4. **The BPMP angle — any MRQ that restarts/unlocks/reloads XUSB firmware?**
   - *No dedicated xusb/falcon MRQ.* **[MEDIUM]** The BPMP ABI (`soc/tegra/bpmp-abi.h`) carries no
     MRQ that reloads or unlocks the xusb Falcon; the xusb-relevant levers are the generic
     `MRQ_CLK` (enable), `MRQ_PG` (power-domain state), and `MRQ_RESET` (assert/deassert/module),
     plus `MRQ_UPHY` for the PHY lanes (not the Falcon). So the BPMP path reduces to: re-assert
     clocks/power (a no-op witness) or a `MRQ_PG` partition cycle (the revival lever) — no
     BPMP-mediated firmware reload for NS software to call (the verify pass confirmed MB2, which owns
     the reload, is a cold-boot applet absent at runtime).

**The verdict this dossier reaches.** The aperture is right; the Falcon is already clocked + powered;
the dead CSB is a halted CORE (not a clock/routing/reset the usual levers reach); and on t234 the
Falcon self-boots its resident carveout image (the OS just waits for `USBSTS.CNR`). So a non-secure
kernel cannot "restart" the Falcon by poking CSB. The one lever that re-runs its self-boot is an
`MRQ_PG` partition OFF→ON (the ELPG-resume mechanism) — the best code lever, but rated **UNCERTAIN**
by the verify pass post-EBS on bare metal (MB2 is gone at runtime; success rides on the Falcon's own
boot-ROM). The cheapest lever overall is Peter's zero-code firmware-slot rollback. The bench settles
it in order, cheapest first, with `USBSTS.CNR` clearing as the single success signal.

**The revival code (compile-gated + DORMANT).** In `xusb_tegra.rs` / `bpmp_tegra.rs`, all under
`feature = "tegra"` (⇒ out of every QEMU regression; non-tegra binaries byte-identical) AND a
run-time `const JB4_ENABLE: bool = false`; nothing is wired into `tegra_early_stop` this arc, so it
is dead-inert. The seat flips `JB4_ENABLE` and adds the calls at the bench.
- `xusb_tegra::jb4_falcon_revive(chan, ids)` — a NON-DESTRUCTIVE readiness check that makes **no CSB
  writes**: (1) baseline (FW header + mailbox owner + a read-only CSB `CPUCTL` witness +
  `USBSTS.CNR`); (2) a witness clock/power re-assert via `bpmp_tegra::jb4_reassert_falcon` (proves
  it is not a dropped clock); (3) a bounded `USBSTS.CNR` poll (~300 ms — the *true* signal); (4) if
  CNR clears → the `MSG_ENABLED` handshake + PASS; else an **honest STOP** naming the two real
  levers. The seat runs it standalone (boot 1, expected STOP) AND after the boot-2 partition cycle +
  JB3 re-run (expected PASS if the Falcon re-booted).
- `bpmp_tegra::jb4_powergate_cycle(chan, ids)` — the PARTITION-RESET revival lever (boot 2,
  double-guarded `JB4_ENABLE` + `JB4_ALLOW_PG_CYCLE`): `MRQ_PG` OFF→ON of XUSBC/XUSBA with a
  `GET_STATE` bracket (proving the rail actually dropped — an ON-only is a ref-counted no-op, which
  is why JB1c never re-booted the halted Falcon). It WIPES the partition, so the seat MUST re-run the
  JB3 chain (padctl + FPCI + ARU + SMMU + MC-SID) after it, then poll `USBSTS.CNR`.
- `bpmp_tegra::jb4_reassert_falcon(chan, ids)` — the IMEM-preserving witness re-assert (clocks
  269/267/270/271 + power ON); confirmed not a fix, kept for the "not a clock" proof + the
  `FALCON_HOST`/`FALCON_SS` leaf clocks absent from the DTB `clocks` list.
The CSB `BOOTVEC`/`STARTCPU` restart and the NS `ILOAD` firmware reload are DELIBERATELY NOT
implemented — the verify pass refuted both for t234 (wrong path / runs through the dead CSB window).

**Decision tree — the bench (cheapest fork first, one question per boot; `USBSTS.CNR` clear = win).**

| Boot | Flip / run | Expected serial | Abort criteria → next |
|---|---|---|---|
| 0 (Peter, ZERO code) | Roll back to the pre-JetPack-6 firmware slot; boot UnaOS unchanged (all JB3 restorations remain required + valid) | The JB2a `PORTSC` CONNECTED lines return with the Falcon running (the gentler EBS exit leaves it alive, `CNR` already clear) → enumeration proceeds through the JB3 fabric | Ports still dead / `CNR` still set → rollback is not the lever; go to boot 1 |
| 1 (non-destructive) | `JB4_ENABLE = true`; wire `jb4_falcon_revive(&chan, &ids)` after `jb3_falcon()` in `tegra_early_stop` | `JB4 — baseline … codesize=0xc85f … USBSTS.CNR=1`; `re-enable/​re-assert … err=0`; then **`CNR still set … STOP`** (expected — proves clocks/power are not the blocker) | `CNR still set` (expected) → the halted core will not self-restart from NS; go to boot 2 |
| 2 (partition cycle — the real lever) | `JB4_ALLOW_PG_CYCLE = true`; call `jb4_powergate_cycle(&chan, &ids)`, then RE-RUN the JB3 chain (jb2c padctl + jb3 fpci/aru/smmu/mc), then `jb4_falcon_revive` again | `PG … state pre=… post-OFF=<dropped>`; `post-ON=…`; `post-cycle XUSB cap0=<alive>`; JB3 chain re-applies; then **`CNR CLEARED (Falcon up)` → `MSG_ENABLED … PASS`** | `post-OFF` shows the rail did NOT drop (ref-counted) → domain pinned, cycle is a no-op → rollback. `CNR still set` after a real drop → the Falcon did not self-boot post-EBS → rollback. |
| 3 | — (no code) | — | NS `ILOAD` reload is refuted (dead CSB + IFR part) and runtime MB2 reload is absent → there is no boot 3; the firmware-slot rollback (boot 0) is the terminal lever. |

**Security posture (for the seat's ledger when this goes live).** All JB4 code is dormant this arc
(no live surface). When enabled it performs non-secure MMIO **reads** of the Falcon CSB + BPMP
`MRQ_CLK`/`MRQ_PG`, and — at boot 2 only — a guarded `MRQ_PG` partition cycle; it makes **no CSB
writes** and weakens no protection (SMEP/WXN/page-perms/checksums untouched). The honest STOP forks
mean a Falcon that will not self-boot ends in a clean report, never a blind escalation.

### JB0 brief — turn the cooling fan back on (safety hygiene; run FIRST on Orin)

Discovered 2026-07-06: when UnaOS takes over from UEFI the **fan stops and the Orin runs hot**.
Same mechanism as JB2c — NVIDIA's `ExitBootServices` teardown disables the fan PWM's clock + reset
(the device-discovery driver's `AutoEnableClocks`/`AutoResetModule` are undone). Scoped from a
3-agent research pass (fan-PWM / thermal-safety / teardown-scope), all cross-corroborated; see the
per-claim confidences below.

**Urgency — no die-DESTRUCTION risk, but genuinely hot (correction from a metal observation).** The
Orin has an OS-independent hardware thermal net armed by NVIDIA BL31/BPMP before UnaOS runs: **103 °C
Tj** = hardware clock-throttle (50/75/87.5 % caps, no OS notified), **105 °C Tj** = a die→PMIC
failsafe that power-cycles the board (cannot be altered in software). So a dead fan can never *cook*
the silicon — worst case is a clean PMIC reset. **BUT those trips sit far above touch-temperature:
in live fire (2026-07-06, pre-JB0 boots) Peter found the heatsink too hot to hold a finger on —
~55–65 °C surface ⇒ ~70–90 °C Tj — with the fan still off and NOTHING throttling.** The board will
happily sit fan-off in that 70–90 °C band indefinitely under light bring-up load and never trip, so
the failsafe does NOT keep it comfortable — it only stops destruction. **Corrected verdict: the fan
is a real need, not mere "hygiene"; do NOT run long fan-off boots.** JB0 runs ~1 s into every Orin
boot (right after the JB1b ping), so once it is in the image the fan comes on almost immediately —
verify it spins before leaning on any long (e.g. JB2c 60 s-window) boot. The hard damage rule still
stands: never run *sustained heavy GPU/CPU load with no heatsink*.

**The fix (confidence HIGH; register model corroborated by Linux `pwm-tegra.c` AND UEFI's own
`TegraPwmDxe`, which drives this same block during boot).** Controller = **PWM3 @ base
`0x032A0000`**, channel 0, one 32-bit CSR at base+0x0. **No fan MRQ exists** (MRQ_THERMAL only
reads temps / sets trips) — the host drives the PWM directly, but the clock/reset prerequisites ride
the same BPMP transport JB1 proved. CSR fields: bit[31]=ENABLE, bits[23:16]=DUTY (n/256), bits[12:0]
=SCALE (frequency only). Ordered:
1. BPMP `MRQ_CLK`/`CMD_CLK_ENABLE` on `TEGRA234_CLK_PWM3 = 107` (0x6B). *(verify-don't-assume the ID
   against `clk-t234.h`.)*
2. BPMP `MRQ_RESET`/`CMD_RESET_DEASSERT` on `TEGRA234_RESET_PWM3 = 70` (0x46). *(verify vs
   `reset-t234.h`.)*
3. **No `MRQ_PG`** — the `pwm3` DT node has no `power-domains`; always-on rail (both the DTS and the
   UEFI teardown confirm PWM gets clock+reset only, never a powergate). So — unlike XUSB — the CSR
   aperture is **not** a gated block: **no new EL3-fatal class** (the XUSB trap was touching a
   *power-gated* block; PWM has no power domain).
4. `w32(0x032A0000, <csr>)` where `csr = ENABLE | (duty<<16)`, `duty = round(pct/100 * 256)`.
   100% = `0x81000000` (count 256=0x100 overflows the nominal 8-bit field into bit24 — the exact
   value mainline emits). **Shipped value is regulated to ~40% = `0x80660000`** (100% was deafening
   on a few-watt board — see the JB0 landed note). (UEFI's own "medium" is `0x80800000` = 50%.)
5. Pinmux is normally already applied by MB1/UEFI on the devkit — only touch `pinmux@2430000` if the
   fan stays silent after 1–4 (MEDIUM confidence).

**Mapping — already covered (verified):** `0x032A0000` (53 MiB) is inside GiB 0, which
`mmu_tegra` maps as one Device-nGnRE block (same block that reaches XUSB `0x3610000` and the BPMP) —
no MMU change. Note: CSR reads/writes appear to work even with the clock off, but the output won't
toggle until steps 1–2 run; benign (no abort), just do the ungate first.

**Scope recommendation: a tiny standalone arc, run FIRST on Orin, before JB2c** — it's the cheapest
teardown-restore (no PG, no pad re-init), it's the #1 safety item, and it keeps the fan decoupled
from JB2c's heavier pad work. Lane: tegra `arch/aarch64` files + the JB1 BPMP MRQ transport (no
shared kernel-core); doc = this file + the jetson resume note. Alternatively fold it in as JB2c's
step 0 (same lane, same transport) if you'd rather one Orin session — integrator's call; the plan
file's follow-on-arc order (`~/.claude/plans/unaos-opus-jetson.md`) should get JB0 inserted ahead
of JB2c either way.

**What else the teardown kills (the "other things to turn on" list, confidence HIGH — from
edk2-nvidia's per-driver EBS config).** Ranked by urgency: **(1) fan PWM3** — JB0 (this);
**(2) USB pads / XUSB** — JB2c; **(3) nvdisplay** — JD1 (also a powergate, `SocDisplayHandoffMode=
NEVER`); (4) PCIe (powergate) and (5) Ethernet/EQOS (clk+reset+PG) — only if/when those subsystems
are needed. **Survives EBS, no action:** PMIC/regulator rails (RegulatorDxe registers no EBS event —
voltages persist), the BPMP itself, and GIC/timer/UART (not device-discovery drivers). So at handoff
the *voltages* are all up; only on-SoC clock/reset/powergate partitions get torn down, and only the
ones a given subsystem needs must be re-asserted.

### JB0 — landed + ✅ METAL-CONFIRMED (fan spins on Orin silicon, 2026-07-06)

Implemented as `bpmp_tegra::jb0_fan_on(chan)`, called from `main.rs` the instant the BPMP channel
is proven by the JB1b ping — **before** the JB1c XUSB ungate, so cooling is restored first. It runs
the three steps above over the just-proven channel: `MRQ_CLK` enable on `TEGRA234_CLK_PWM3` (107),
`MRQ_RESET` deassert on `TEGRA234_RESET_PWM3` (70), then a PWM3 CSR write. **All three constants
verified against mainline** (`tegra234-clock.h` / `tegra234-reset.h` / `pwm-tegra.c` +
`tegra234.dtsi pwm@32a0000`): clock/reset IDs correct; the duty count = `round(fraction * 256)` at
shift 16 (100% = 256 = `0x100`, which overflows the nominal 8-bit field into bit 24 — so full-on is
`ENABLE | (0x100<<16)` = `0x8100_0000`, not the `0x80FF_0000` first guessed). Best-effort: a failed
clock/reset MRQ prints and skips (no-fan is not fatal — the hardware thermal net still protects the
die); the CSR is always-mapped + always-powered, so the write cannot EL3-fault.

**Metal result (attended boot):** the whole chain ran clean on Orin silicon — `JB0 — fan PWM3 clk
107 enable -> err=0` → `reset 70 deassert -> err=0` → `fan ON … CSR<-… (readback matches) -> PASS`
→ JB1c XUSB ALIVE → Controller Started → **CAPSTONE 6/6**. **The fan physically spun.** First run at
100% (`0x8100_0000`) was deafening (a headless bring-up board draws only a few watts), so the
shipped value is **regulated to ~40% duty: `PWM_FAN_DUTY = 0x8066_0000`** (`ENABLE | 0x66<<16`,
102/256) — confirmed on metal (`readback 0x80660000`), much quieter, ample cooling, CAPSTONE 6/6.
Retune trivially: duty = `round(pct/100 * 256)`, CSR = `0x8000_0000 | (duty<<16)`.

**We do NOT need closed-loop thermal management.** The Orin's BL31/BPMP hardware thermal net
(103 °C throttle / 105 °C PMIC cutoff, OS-independent) guarantees safety regardless of fan value,
and UnaOS's light workload (CAPSTONE / polled xHCI / keyboard pump, a few watts) sits in a stable
cool band at a fixed 40%. Varying RPM by temperature is a pure acoustics/heavy-load nicety — if ever
wanted, the cheap form is a periodic `MRQ_THERMAL` Tj read stepping the fan through 2–3 duty bands
(Linux cooling-levels style), not a control loop. Filed as a future arc, not a JB0 blocker.

**⚠ Build hazard (cost several attended boots — recorded so it doesn't recur):** an *incremental*
`esp-jetson` build produced a **corrupt kernel.elf** (355 KB vs the correct ~221 KB — a ~57% `.text`
bloat, the signature of `overflow-checks`/`debug-assertions` sneaking on). It hash-flashed to the
card faithfully but **faulted on the first instruction at EL2, before any serial** — a dead hang
right after `Bootloader Started`, indistinguishable from a firmware EBS stall. A full `./arroyo
clean` + rebuild reproduced the correct 221 KB binary and booted. **Lesson: sanity-check the kernel
size before flashing** (a 60-line change must not balloon the binary), and prefer a clean build for
metal media. Also: `./arroyo clean` wipes `target/`, which will delete an in-progress serial capture
there — keep the bridge log outside `target/`.

Gate: `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green; x86 `test` MISSION SUCCESS; virt GICv3
`test-arm` CAPSTONE 6/6; Pi `kernel8` builds; `esp-jetson` links. Changes are entirely tegra-cfg-gated
(non-tegra binaries byte-identical).

### JB5 + JB6 — the Falcon "inherit, don't revive" pivot (attended bench, 2026-07-08)

**JB5 closed the revival question — negative.** Five attended probe boots plus a full read of NVIDIA's
edk2-nvidia source established that a non-secure kernel **cannot** re-boot the halted XUSB Falcon: MB2
boots it once per cold boot from its IFR image, and that self-boot is a **one-shot, un-re-armable from
non-secure** (five register / clock / power / PG-cycle / faithful-replay families tried on silicon —
every one left `CPUCTL=0xffffffff`). UEFI's own cold-boot D→A→D power-gate dance never re-boots it
either: `DeviceDiscoveryLib` **vote-refcounts** the power gate, so a Deassert on an already-ON domain is
a vote++ with **no MRQ** and the Falcon is never actually cycled. Revival is not the lever.

**JB6 is the lever: don't revive — *inherit*.** NVIDIA's `XhciControllerDxe.OnExitBootServices` tears
the XUSB block down on a Device-Tree boot (USBCMD←0, `UsbPadCtlDxe DeInitHw`, power-gate Assert), **but
self-skips the entire teardown when an ACPI table is present** — `EfiGetSystemConfigurationTable(
&gEfiAcpiTableGuid)` succeeds → immediate `return` (source-verified). So the **bootloader installs a
minimal, spec-correct dummy ACPI 2.0 RSDP+XSDT** into the UEFI config table immediately before
`ExitBootServices` (`crates/bootloader/src/main.rs::install_tegra_acpi_shim`), runtime-gated on a
`tegra234` substring in the firmware DTB so QEMU `esp-arm` stays byte-identical. The install's blast
radius is a single callback: adding a table under `gEfiAcpiTableGuid` signals that event group, firing
only EqosDeviceDxe's `UpdateACPIMacAddress`, which walks the ACPI **SDT protocol** (never our RSDP) and
early-returns when no SDT/DSDT is present — so a zero-entry XSDT is safe (both RSDP checksums and the
XSDT are made valid regardless).

**Metal result — the teardown-skip is PROVEN (attended, 2026-07-08).** A/B of the raw XUSB handoff
state, prior no-shim boot vs the JB6 shim boot:

| Handoff signal | Prior boot (no shim) | JB6 boot (shim) |
| --- | --- | --- |
| XUSB power gates (PG 12 / 10 `GET_STATE`) | `0x0` / `0x0` — torn OFF | **`0x1` / `0x1` — ON** |
| FPCI `CFG_1` | `mem=0 busmaster=0` | **`mem=1 busmaster=1`** |
| FPCI BAR4 / BAR7 | `0x0000000c` unprogrammed | **`0x0360000c` / `0x0365000c` programmed** |

UnaOS inherits a **powered, FPCI-configured** XUSB block instead of a torn-down dead one — the
"inherit, don't revive" the whole JB1–JB6 arc chased. The shim caused zero instability (the boot ran
clean through `CAPSTONE COMPLETE — all 6 sync primitives`), and the run-F kernel path is
non-destructive (`JB5_RUN_E_REPLAY=false` retires the run-E power-cycle replay that would kill an
inherited-live block; the read-only raw-handoff witness + a `jb1c_ungate_xusb` no-op run instead).

**Two clean next arcs remain — the inherited Falcon core is halted, and enumeration is blocked
downstream.**

- **(A) Halted Falcon core.** `CPUCTL` still reads `0xffffffff`, and this is **not a code bug**:
  UnaOS's CSB access (BAR2 `ARU_C11_CSBRANGE@0x9c` page-select + `CSB_BASE@0x2000` window, `CPUCTL@0x100`)
  is byte-identical to NVIDIA's own T234 path (`UsbFalconLib.c::FalconMapReg`, gated by the comment
  `/* Set Base 2 adress, only valid in T234 & T264 */`). The `jb6_csb_sweep` probe proved the
  page-select **sticks** (write `0x1234` → readback `0x1234`; `page_rb` tracks `page_want` for every
  page) yet the CSB data window returns all-ones for every address — the ARU wrapper is alive but the
  **Falcon core behind it is unresponsive (held in reset / clock-gated)**. The `fw_hdr` path reads the
  firmware *image* header fine (it doesn't need the core executing), confirming "fw loaded, core not
  running." UEFI idled the Falcon core before EBS, independent of the teardown we skipped. JB6 thus
  moves the problem from *"revive a power-gated dead block"* (proved impossible from NS) to *"start a
  powered, halted core"* — a reset-deassert lever, a different and more tractable arc.
- **(B) XUSB StreamID mismatch.** Enumeration reaches ENABLE_SLOT then stalls with
  `event ring … writes never reach DRAM`: the SMMU stream is opened for `SID=0xe` (the DTB's XUSB iommu
  id) but the MC `XUSB_HOSTR` StreamID override reads `0x0`, so XUSB DMA is tagged SID 0, never matches
  the opened stream, and event-TRB write-backs never land in DRAM. An MC-StreamID / SMMU arc,
  orthogonal to the Falcon.

**Committed state.** The JB6 bootloader shim ships live (tegra-gated). The kernel JB5/JB6 probe
instrumentation ships **active behind `JB5_PROBE=true`** (read-only witnesses + `jb6_csb_sweep`) as the
diagnostic base for arcs A/B; the JB4 revival levers stay dormant (`JB4_ENABLE=false`,
`JB4_ALLOW_PG_CYCLE=false`); the destructive run-E replay is retired (`JB5_RUN_E_REPLAY=false`). Also
kept: the `fdt_tegra` `XusbIds.clocks` cap 8→9 fix (the `usb@3610000` node lists 9 clocks; the 8-slot
cap silently dropped `TEGRA234_CLK_PLLE`).

**Gate:** `./arroyo check` both arches green; `UNAOS_TEGRA=1 ./arroyo esp-jetson` links
(`kernel.elf` 246 KB, healthy); virt `test-arm` green (storage_slot=1, and the shim is correctly a
**no-op** on the QEMU virt DTB — non-tegra path byte-identical). Metal: JB6 teardown-skip A/B confirmed
on Orin silicon, boot clean through CAPSTONE.

**⚠ Build hazard addendum (a new flavor of the JB0 355 KB trap).** `./arroyo test-arm` calls
`prepare_aarch64` **without** `UNAOS_TEGRA=1`, so it rebuilds `kernel.elf` as the **non-tegra
QEMU-virt** kernel (~355 KB — full generic xHCI, no Tegra UART / GICv3 / JB code) and repackages it
into the same `target/aarch64_esp`. Running `test-arm` after `esp-jetson` silently clobbers the tegra
media. **Always rebuild `UNAOS_TEGRA=1 ./arroyo esp-jetson` after any `test-arm`, and size-check
`kernel.elf` (~248 KB tegra vs ~355 KB virt/corrupt) before flashing.** The size-check caught it here
before a wasted attended boot.

### JB7 — arc B refuted, arc A closed at the non-secure wall (attended bench, 2026-07-08)

A close read of the JB6 run-F serial (`unaos-jetson-jb6-serial.log`) settles the two "next arcs" the
JB5+JB6 section left open: **arc A (the halted Falcon core) is the only real blocker, and arc B (the
"XUSB StreamID mismatch") is a misdiagnosis** — the event ring is empty because a halted command engine
issues no DMA, not because DMA is dropped.

**Arc B, retired.** The StreamID/SMMU path is already correct, and the fault census is clean:

| Evidence (run-F serial) | Reading |
| --- | --- |
| `MC SID HOSTR/HOSTW <- 0xe: rb=0x0000000e/0x0000000e` | The MC StreamID override **sticks**. The JB5+JB6 note's "reads `0x0`" is the *pre-fix first-touch* (`jb3_open_stream`), not the operative post-`jb3_mc_sid_fix` value. |
| `inst0/inst1 OPEN: SMR[0] rb=0xff00000e S2CR[0] rb=0x00000000`, `CB0 armed` | SMR matches the decorated SIDs (mask `0x7f00`); S2CR=translate through the identity CB0; USFCFG=1. Correctly configured. |
| `inst{0,1} {pre,post-attach} faults: sGFSR=0x00000000`; CB0 `FSR` unchanged; `MC INTSTATUS=0x00000000` | **Zero faults, before and after the attach.** With USFCFG=1 a SID-mismatched write would latch a USF fault naming the SID. Nothing latches ⇒ **no XUSB DMA is ever attempted.** |

The baton's proposed arc-B fix (S2CR bypass) was moreover **already refuted on metal** (boots 5/6: bypass
matched, fault-free, DMA still swallowed — the MB2 policy "SMMU external bypass disable" refuses
untranslated traffic; the code moved to identity-translate). Arc B is not independently testable until the
Falcon runs, and its config is already in place for when it does.

**Arc A, characterized.** `CPUCTL=0xffffffff` (halted=1 stopped=1) at *every* witness stage — raw-handoff
through post-attach — and nothing moves it (`jb3_falcon`'s CSB STARTCPU restart: `CPUCTL rb=0xffffffff
(spins 100000)`, the wrong path for t234). `jb6_csb_sweep` proved the BAR2 CSB **page-select sticks**
(`page_rb` tracks `page_want` for every page) while the data window reads `0xffffffff` throughout — the ARU
wrapper answers (`BAR2[0x000]=0x00140009`) but the Falcon core behind it does not. Ports train fine
(`port 1/6/7 CCS=1 … U0` — the port state machine is hardware, independent of the Falcon), the driver
reaches ENABLE_SLOT, and the watchdog fires because the halted command engine never DMA-reads the TRB nor
DMA-writes a completion. On Tegra XUSB **the Falcon *is* the xHC command engine**; a halted Falcon means no
DMA of any kind, which is exactly the zero-fault census above.

**Two read-only probes were added (compile-gated `feature="tegra"`, run-time `JB5_PROBE`-gated → QEMU
byte-identical), wired into the raw-handoff block before any XUSB-affecting MRQ:**

- **`bpmp_tegra::jb7_clocks_query`** — MRQ_CLK `CMD_CLK_IS_ENABLED` (a pure query) for all 9 DTB clocks +
  the 4 Falcon leaf clocks (267/269/270/271). `jb1c_ungate_xusb` only proves each ENABLE *acked* (err==0);
  this reports the clocks' *actual* state.
- **`xusb_tegra::jb7_csb_cfg_read`** — a BAR2-vs-alternate-CFG CSB cross-read of `CPUCTL`. Added, then
  **removed** after the metal boot proved it EL3-fatal (see below); the retirement note stands in
  `xusb_tegra.rs` where the function was.

**Attended bench (2026-07-08, native microSD) — three findings close arc A:**

- **The alternate CFG CSB aperture is EL3-fatal.** `jb7_csb_cfg_read`'s first access to the FPCI/CFG CSB
  window (`XUSB_FPCI+0x41c`/`+0x800`, the `UsbFalconLib.c::FalconMapReg` else-branch FalconUtil uses inside
  UEFI) trapped to BL31 — `Unhandled Exception in EL3`, `esr_el3=0xbe000011` (EC 0x2F = SError, an async
  CBB/fabric abort), `far_el3=0` — and killed the boot. Post-EBS on the inherited halted block that aperture
  is unrouted, so touching it is the JX1 EL3-fatal class (an SError cannot be guarded from EL2). The probe
  was **removed**; the BAR2 aperture (`jb6_csb_sweep`) is the only usable CSB path and cleanly reads
  `0xffffffff`. Two apertures behaving differently (BAR2 decodes-but-floats vs CFG unrouted) is itself
  confirmation the core is dead behind a partially-live ARU.
- **Boot-medium bisect (A2) — refuted.** Booted from the board's **native microSD slot (SDMMC)**, not a USB
  reader — the first Falcon-witness boot ever taken off a non-USB medium. `witness[raw-handoff]:
  CPUCTL=0xffffffff` all the same. The halt is **not** the USB-boot path; it is universal.
- **Clock census — core-clocked but reset-held.** All 9 DTB clocks read `=1`, including the Falcon **core**
  clock 269; the two Falcon **leaf** clocks absent from the DTB list read gated — `CLK 270 (FALCON_HOST)=0`,
  `CLK 271 (FALCON_SS)=0`. Not the lever: JB4 already enabled 270/271 on metal (`re-enable XUSB clk
  270/271 -> err=0`) and `CPUCTL` stayed `0xffffffff`. Core clock on + core halted = **held in reset**, not
  clock-gated. The clean boot ran through **CAPSTONE 6/6**.

**Verdict — arc A is at the non-secure wall.** Every non-destructive NS lever is tried or ruled out: CSB
STARTCPU (wrong path for t234), clock reassert (269 on, 270/271 enable no-ops), power/PG reassert (JB4/JB5,
retired), the boot-medium bisect (universal halt), the alt CFG aperture (EL3-fatal), and MRQ_RESET (no
`resets` on `usb@3610000`; the only BPMP reset is the retired MRQ_PG cycle). The core is held in reset by an
agent outside NS reach — UEFI's `XhciControllerDxe.Start` handling, or MB2/secure-world. Starting it needs
secure-world (BL31/MCE), a custom MB2, or a firmware-slot change — outside the executor's NS lane. This
mirrors JB5's revival verdict: **a non-secure kernel cannot start the halted XUSB Falcon.** The next jetson
XUSB swing is therefore a bootloader/UEFI-side question — can the JB6 shim also suppress
`XhciControllerDxe.Start` so UnaOS inherits MB2's still-running Falcon? — a fresh arc, or a pivot off USB.

**Gate:** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` both arches green (probes compile clean, zero new
warnings); `UNAOS_TEGRA=1 ./arroyo esp-jetson` links, `kernel.elf` 254,536 B tegra (120 `tegra:` strings);
virt `test-arm` green (`storage_slot=1`, byte-identical — all JB7 code gated off). Metal: native-microSD
boot clean through CAPSTONE 6/6 with the clock census; the removed CFG probe's EL3 fault is recorded above.

### JB8 — pre-EBS Falcon witness + reconnect lever, and the IFR-autoboot discovery (loader-side arc)

JB7 closed arc A "at the non-secure wall" on the premise that starting the Falcon core needs a reset lever
NS can't reach. A source read of edk2-nvidia (r36.4.0-updates, the JetPack-6 branch this board runs, plus
main) overturns a load-bearing part of that premise:

- **Nothing in UEFI ever halts the Falcon core.** There is no STOPCPU/CPUCTL-halt anywhere in the tree. The
  only teardown levers are BPMP: the driver's `OnExitBootServices` asserts the XUSBA/XUSBC power gates
  (MRQ_PG — PG assert implies partition reset), and a *second*, framework-level EBS teardown
  (`DeviceDiscoveryOnExitBootServices`) gates clocks + asserts the DT resets (MRQ_RESET). **Both** carry the
  same ACPI-table skip, so the JB6 dummy-ACPI shim suppresses both — consistent with JB6's live-block
  inheritance.
- **T234 UEFI never starts the Falcon via CPUCTL.** In `XhciControllerDxe.Start` (after a PG
  deassert→assert→deassert cycle, padctl `InitHw`, and FPCI CFG_4/CFG_7/CFG_1 programming) it polls
  `USBSTS.CNR` for 200 ms: if CNR clears, firmware is already alive from the boot chain (MB2 — "Skipping
  powergate XUSB") and the load is **skipped**; else it runs `FalconFirmwareIfrLoad` — **IFR DMA autoboot**:
  copy the `xusb-fw` flash-partition blob (from `UsbFirmwareDxe`) into a DMA buffer of
  `EfiRuntimeServicesData` (survives EBS), then three writes to the **AO aperture** (padctl DT reg region 1):
  `AO+0x1bc IFRDMA_CFG0` ← buffer PA[31:0], `AO+0x1c0 IFRDMA_CFG1` ← PA[39:32], `AO+0x1c4
  IFRDMA_STREAMID` ← 0xE — and the Falcon's ROM engine fetches and boots the firmware itself. Plain NS MMIO
  + NS DMA; **no secure world involved**. The legacy CSB `BOOTVEC`+`CPUCTL_STARTCPU` path (what JB3 tried) is
  T186/T194-only. `Start` runs unconditionally at BDS connect (driver-binding on the DeviceDiscovery DT
  handle; DEPEX = padctl + xusb-fw protocols), not just when USB is used.

So the "reset-held core" may in fact be a **never-IFR-restarted core after the Start PG cycle** — and IFR is
an NS-reachable start lever the kernel (or loader) can pull, provided the AO aperture and a firmware image
are in hand (post-EBS, `IFRDMA_CFG0/1` should still hold the runtime-services buffer PA).

**JB8 ships the discriminating probe, loader-side** (`crates/bootloader`, runtime-gated on the tegra234 DTB
sniff — now factored into `dtb_is_tegra234`, shared with the JB6 shim; QEMU virt untouched at runtime):

- `jb8_falcon_witness("pre-EBS")` — runs immediately before the JB6 shim + `exit_boot_services`, while
  `XhciControllerDxe` still owns a live block: FPCI CFG_0/CFG_1/CFG_7, then (BAR2 self-located from CFG_7,
  never assumed) the kernel's exact JB3 CSB recipe — `CPUCTL`, `BOOTVEC`, fw codetag/codesize via the
  FW_SCRATCH ioctl — plus `USBSTS.CNR` via BAR0 (pre-EBS CNR discriminates "MB2 FW alive, load skipped"
  from "IFR load attempted"; post-halt CNR remains a stale latch, JB7). One bit decides the arc:
  `CPUCTL!=0xffffffff` pre-EBS ⇒ the kill is in the EBS window (huntable from the loader);
  `==0xffffffff` ⇒ `Start`'s own PG cycle (or earlier) left it dead and the lever is a forced re-`Start`.
- `jb8_reconnect_lever()` — **separate risk media**, bootloader feature `jb8lever`
  (`UNAOS_JB8_LEVER=1 ./arroyo esp-jetson`): `DisconnectController`+`ConnectController(recursive)` on every
  `Usb2Hc` handle, forcing a fresh `XhciControllerDxe.Start` — a fresh PG cycle + (if CNR stays set) a fresh
  IFR firmware load — at the last moment before handoff, then a `post-reconnect` witness re-read. Runs after
  the kernel/DTB are fully in memory, so tearing a USB boot volume's stack down is safe. Flash this only
  after the plain witness reads dead.

Bench matrix (attended): boot the plain media, read `JB8[pre-EBS]` off the UEFI console/serial, compare
with the kernel's raw-handoff witness. Dead pre-EBS → flash the `jb8lever` media. If the lever's
`post-reconnect` witness shows `CPUCTL` sane, the *kernel-side* follow-on is the IFR restart: read
`IFRDMA_CFG0/1` back from the AO aperture post-handoff and re-trigger autoboot (also re-examine the 0xE
IFRDMA StreamID against the retired arc-B census before writing it).

**Gate:** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` both arches green; `UNAOS_TEGRA=1 ./arroyo
esp-jetson` links (`kernel.elf` 254,536 B tegra, 120 `tegra:` strings) with and without `UNAOS_JB8_LEVER=1`;
virt `test-arm` green (`storage_slot=1`, zero panics — JB8 is loader-side and DTB-gated, QEMU inert).

#### JB8 bench verdict (attended, 2026-07-08 pm, USB-reader boots — serial `unaos-jetson-jb8-serial.log`)

Five metal boots (`8513f0e` fixed a first-media crash loop: an unprogrammed CFG_7 read `0x1ff`, a sloppy
`& !0xf` mask dereferenced it — exact masks + mem-decode guard now; `504dc3c` re-based the witness on the
DT-fixed windows). Findings, in escalating order of importance:

1. **UEFI never programs the FPCI CFG BARs.** CFG_4/CFG_7 read raw garbage (`0x0180ff05`/`0x1ff`) on every
   boot, pre- and post-connect, while USB-reader boots demonstrably work — the NVIDIA driver drives the
   block purely via the DT-fixed addresses. FPCI CFG state is not a proxy for driver state; witness gating
   moved to "Usb2Hc handle exists".
2. **A plain auto-boot never connects XhciControllerDxe at all** (no Usb2Hc handle, block unpowered).
   Every previous "raw-handoff" reading is conditioned on how the boot was launched. The lever's
   connect-all handles this; `DisconnectController` on the Usb2Hc handle fails `INVALID_PARAMETER` on this
   firmware (twice, handle fresh from `locate_handle_buffer`) — unexplained, needs a follow-up (try the
   `driver_image` param, or disconnect the parent NonDiscoverable handle).
3. **⭐ `CPUCTL=0xffffffff` NEVER meant "halted core."** The decisive read: pre-EBS, driver live, xHC
   running (`USBSTS=0x10`, HCH=0, CNR=0), USB enumeration in progress — and CPUCTL/BOOTVEC *still* read
   `0xffffffff` while the fw-header ioctl answers (`codesize=0xc85f`). The Falcon is **alive and
   CSB-locked** (signed FW at raised priv level → external CSB reads float all-ones; the ARU mailbox
   services still respond). **Every "halted/reset-held Falcon" verdict from JB3→JB7 read a locked
   register, not a dead core.** JB7's "NS wall" dissolves: there was never a stopped core to start.
4. **The real failure is the DMA path, register path is fine.** At kernel time (JB6 shim active, generic
   XhciDxe's un-gated `XhcHaltHC` being the only EBS action): the kernel restarts the xHC (HCH 1→0), port
   resets complete, three ports link-train to U0 with `CCS=1 PED=1` — but the `enable-slot` command times
   out: command-ring fetches / event-ring writebacks never touch DRAM, with a **clean fault census** (JB7's
   zero-faults observation, now with the opposite meaning: DMA is *attempted* by a live engine and
   silently goes elsewhere/nowhere). The JB3 mailbox MSG_ENABLED no-ACK is the remaining witness that the
   FW may not be *servicing* requests post-handoff — discriminating "FW alive but DMA misrouted" from "FW
   idled by the EBS halt" is the next arc's first probe.

**Next-arc shape (fresh brief):** kernel-side, two probes — (a) a CPUCTL-free FW-liveness witness (mailbox
retry + FW scratch heartbeat), (b) DMA-path forensics under the live-Falcon premise: where do event-ring
writes go (SMMU S2CR/CB actually bound to stream 0xe at write time? stale UEFI SMMU context translating
IOVA≠PA? MC override vs the FW's own StreamID field) — arc B's question, reopened with arc A dead.

### JB9 — FW-liveness without CPUCTL + DMA-path forensics (kernel-side arc)

JB8's verdict reframed everything this arc stands on: the Falcon runs, CPUCTL/BOOTVEC are CSB
priv-locked reads (never a liveness witness on this firmware), and the real failure is the DMA
path — register ops healthy (ports link-train to U0, `CCS=1 PED=1`), but `enable-slot`
watchdog-times-out because command-ring fetches / event-ring writebacks never touch DRAM, with a
clean SMMU/MC fault census. JB9 ships two kernel-side probes (all `tegra`-feature +
`JB9_PROBE`-gated, QEMU byte-inert):

**A — the CPUCTL-free FW-liveness witness** (`xusb_tegra::jb9_fw_alive`), run at three points:
`raw-handoff` (after the JB5 minimal BAR2 route, before any XUSB-affecting MRQ),
`post-xhc-restart` (inside `jb2b_attach`, right after the shared driver's halt+HCRST+CNR init),
and `post-enum-attempt` (after the enumeration window closes). Each print is one verdict line
built from three CPUCTL-free signals:
1. *fw-header identity* through the ARU ioctl (the aperture JB8 proved answers on a locked core):
   codetag/codesize + `fwimg_checksum`@0x28 / `fwimg_created_time`@0x2c (mainline
   `tegra_xusb_fw_header` layout) — four coherent words a floating aperture cannot fake;
2. *scratch heartbeat*: the proven ARU range `[0x0,0x140)` swept twice ~10 ms apart — any word a
   live FW updates between sweeps is a heartbeat;
3. *MSG_ENABLED, patiently*: 5 spaced claim→send→~10 ms-ACK-poll→release attempts over ~100 ms
   (JB3's single ~200 µs try is the one datum suggesting the FW may not service requests
   post-handoff; a busy FW deserves patience before that verdict sticks).
Verdict line: `JB9-A [tag] — verdict: FW-ALIVE|FW-SILENT (hdr=… heartbeat=… mbox=… attempts=…)`.

**B — DMA forensics at enable-slot-pending time.** The pump loop inside `jb2b_attach` fires two
read-only captures at t≈200 ms and t≈5 s into the window — per the JB8 log, squarely inside an
enable-slot watchdog attempt (~340 ms each, 3 per port), i.e. while a live engine is actively
fetching a command ring that never lands. Each capture:
- `smmu_tegra::jb9_stream_dump` — the SMR matching SID 0xe and its S2CR routing on both NISO1
  instances, then the FULL context bank S2CR points at (SCTLR/TTBR0/TCR/TCR2/MAIR0 + FSR/FAR)
  with an explicit **"is TTBR0 OUR JB3 identity table?"** verdict — the prime suspect is a stale
  UEFI context translating IOVA≠PA (silent mis-landing explains the zero faults) — plus the MC
  HOSTR/HOSTW overrides + error log *at that instant*;
- `xusb_tegra::jb9_fw_sid_view` — the SID the firmware side is configured to tag: ARU
  `IFRDMA_CFG0/1`+`STREAMID_FIELD` (BAR2+0xe0/0xe4/0xe8) and the AO-side IFR-autoboot trio
  (`IFRDMA_CFG0`@AO+0x1bc, `CFG1`@+0x1c0, `IFRDMA_STREAMID`@+0x1c4 — JB8's edk2 source read),
  the AO base DTB-resolved from `padctl@3520000` reg region 1 (`fdt_tegra::xusb_padctl_ao`;
  absent ⇒ printed SKIP, never a guessed aperture);
- `xusb_tegra::jb9_ring_scan` — did the event-ring writeback land NEAR the target? The event
  ring's first four TRB slots (at-target), then a ±2 MiB RAM sweep around the ring for the
  command-completion fingerprint (TRB qword0 pointing into the command-ring page + type 33),
  clamped to the DRAM base. A hit at a wrong PA names the stale-translation delta directly.

Hazard posture: no CFG-path CSB touch (EL3-fatal, JB7), no FPCI BAR dereference (JB8 masks
lesson — the probes ride the already-routed windows), AO read only from a DTB-resolved base with
a JX1 first-touch announce line. The only writes are the mailbox handshake words `jb3_aru_probe`
already writes and the CSB page-select.

**Gate:** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` both arches green; `UNAOS_TEGRA=1
./arroyo esp-jetson` links (kernel.elf 269,480 B tegra, 137 `tegra:` strings — grown from JB8's
254,536 B by the probe code, well under the ~355 KB corrupt-bloat signature); virt `test-arm`
green (`storage_slot=1`, zero panics — JB9 is `tegra`-gated, QEMU byte-inert).

#### JB9 bench verdict (attended, 2026-07-08 pm, ~10 boots — serial `unaos-jetson-jb9-serial.log`)

**Answer: OTHER — the fabric was never broken; UnaOS was breaking it.** The JB9 probes eliminated
every standing hypothesis, then a live-debug ladder (JB9b→JB9k, one lever per boot) found and fixed
the real, three-part cause. USB enumeration now works on Orin silicon: both halves of a VIA VL2109
hub enumerate (USB3 root port 1 + USB2 root port 6), device descriptors and hub bring-up complete
over real DMA into the >4 GiB event ring, and DISABLE_SLOT/ADDRESS_DEVICE/EP0 transfers all
round-trip. The chronicle:

- **JB9-A** (three points + JB9d loader-side pre-EBS): the ARU mailbox NEVER answers MSG_ENABLED
  from NS — *including pre-EBS while the FW is provably enumerating USB*. Mailbox silence means
  nothing on this firmware; the JB3 no-ACK was a red herring. The fw-header ioctl also answers
  across a true PG cycle (it reads the AO-configured DRAM buffer, not a running FW) — demoted as a
  liveness witness. The ARU scratch heartbeat found only one flaky bit (BAR2+0x18).
- **JB9-B**: SMMU bound to OUR identity CB (stale-UEFI-context hypothesis dead), MC overrides
  correct, zero faults, nothing near-target. AO IFR view: `IFRDMA_CFG0/1` hold the fw buffer PA;
  `IFRDMA_STREAMID=0x7f`. **JB9b**: the AO retag to 0xe is NS-REFUSED (even freshly post-PG-cycle);
  accepting the 0x7f class at the SMMU changed nothing — no XUSB DMA was reaching the SMMU at all.
- **JB9c**: a TRUE MRQ_PG rail drop (post-OFF=0x0 verified) neither restarts the FW nor unlocks AO —
  the t234 ROM does NOT re-run IFR autoboot on a bare PG-on; only `XhciControllerDxe.Start` ever
  loads this Falcon. ⚠ The PG cycle *destroys* the only firmware instance — never run it on an
  inherit-path boot.
- **JB9e**: a NOOP into an ALL-<4 GiB hand-programmed interrupter also lands nothing after HCRST
  (and UEFI's own event ring turns out to live >4 GiB anyway) — address theory dead.
- **⭐ JB9f (inherit-run)**: at raw handoff, bare `RS=1` on UEFI's own halted state — with NO reset —
  posts a Port-Status-Change TRB into UEFI's event ring within 200 ms. **The firmware was alive the
  whole time; the failure was in UnaOS's takeover.**
- **The three real bugs, fixed in order:** (1) **HCRST kills the inherited Falcon's service loop**
  (JB9g `JB9G_NO_HCRST`: halt-only takeover, reprogram while halted, RS=1 — xHCI-legal, no reset);
  (2) the JB3 fabric chain **mutates a working configuration** (JB9h `JB9H_SKIP_CHAIN`: skip SMMU
  re-arm/MC/FPCI/ARU/padctl/CSB-poke entirely on the inherit path — with it skipped, enable-slot
  COMPLETES: command completions land in the high event ring; the MC override reading 0x0 — arc B's
  founding "torn-down link" — is simply what the working config looks like); (3) **HCCPARAMS1.CSZ=1**:
  the Tegra xHC uses 64-byte contexts and the shared driver was hard-coded 32-byte stride — the
  cause of ADDRESS_DEVICE code-17 Parameter Error (fixed shared-driver-wide via
  `context::CTX_WORDS`, tegra=16/others=8, Peter-approved shared-file change; QEMU regression
  byte-identical). Plus two conventional driver gaps found immediately after: PORTSC speed ID 5
  (SuperSpeed+) had no MPS0 mapping (→ 512), and Full-Speed EP0 babble now learns MPS0=64 per port
  for the FSM's retry (`fs_ep0_mps64`). JB9i (DISABLE_SLOT 1..8 eviction of UEFI's stale slots) is
  retained as takeover hygiene.

**Remaining (next arc):** the hub-downstream walk only descends one level (Peter's keyboard/mouse/
storage sat behind nested VL2109 hub layers; `storage_slot=0`); port 7's FS device passes the
babble-learn then watchdogs at dev-desc (needs a fresh port reset in the retry flow); the JB4/JB5
chain code paths should be formally retired/gated for inherit-path boots; and a direct-to-root-port
keyboard boot is the quick win to demonstrate `keyboard ARMED` end-to-end. **These four are JB10,
below.**

### JB10 — nested-hub descent, FS Evaluate-Context, root-keyboard readiness, inherit-path housekeeping

JB10 follows the JB9 verdict (USB enumerates on the Orin). It is **QEMU-green + code-review clean;
the USB-behaviour halves are metal-pending — QEMU cannot exercise them** (its regression attaches
devices only on root ports, no `usb-hub`, and is lenient about EP0 MPS), so items 1–3 below are
verified only by construction and an adversarial 5-lens review, not on silicon. They land as levers
for the next attended bench. Item 4 is pure hygiene and needs no bench.

> **✅ JB10 METAL VERDICT (attended bench, 2026-07-08 — all four confirmed in one boot).** Serial
> `~/unaos-bench/jetson-serial-2026-07-08-180338.log`. **Item 1 (nested-hub):** the VIA VL2109 chain
> enumerated two tiers deep — `HUB DETECTED (slot 4)` → `HUB-BEHIND-HUB DETECTED (slot 5, 2109:2813,
> route 0x2 tier 1)` → descended → tier-2 devices at route `0x22`/`0x32`/`0x42` (route-string math
> exact on silicon) → a **Low-Speed keyboard (slot 8, route 0x42, tier 2) `keyboard ARMED (root port
> 6) -> PASS`**, and typing came through end-to-end (`KEY 'h' 'e' 'l' 'l' 'o'` at EL1) — so the LS-child
> TT (DW2) programming is correct on hardware too. **Item 2 (FS Evaluate-Context):** the JB9 port-7
> blocker cracked — `[usb fs-mps] slot 10 (FS port 7) … bMaxPacketSize0 = 64 … EP0 MPS0 -> 64
> (Evaluate Context OK)`: the strict Tegra FW **accepted** the in-place Evaluate Context (the
> review-caught EP0-offset fix was right), so the FS device learns MPS0 and reads its descriptor
> instead of going silent after the old teardown churn. **Item 4:** JB9 diagnostic suite silent
> (0 `FW-ALIVE`/`jb9f`/`ring_scan` lines). CAPSTONE 6/6, clean EL2→EL1 drop. **Still open (documented
> follow-up):** storage-behind-hub — slot 6 (Alcor `058f:6362`, tier 2) enumerated but "no HID
> interrupt endpoint"; downstream storage is not yet claimed, so `storage_slot` stays 0.

> **Display (why the panel is dark — precise finding, 2026-07-08 bench).** The JetPack UEFI publishes
> its GraphicsOutput in **`BltOnly` mode**: 5 modes, current 1920×1200, every one `fmt=BltOnly` — i.e.
> a `Blt()` boot-service with **no linear framebuffer** (and `Blt()` is gone after ExitBootServices).
> The bootloader logs `GOP: active mode has no linear framebuffer; booting without a display`
> (`crates/bootloader/src/main.rs@450`) and the kernel takes the headless path (`JM7 — GOP fb
> addr=0x0`, banner `headless serial console`). So all boot/CAPSTONE output goes to UARTC serial, never
> the panel — even though the firmware itself IS driving the monitor at 1920×1200 (its display
> controller is live and scanning out a framebuffer from DRAM; the panel holds the firmware's last
> frame). The UEFI-GOP route to a framebuffer is a **dead end** on this board. Getting pixels needs
> UnaOS to **inherit the firmware's live scanout FB** (read the Tegra234 nvdisplay scanout base, map
> it, blit — the JB6→JB9 "inherit, don't re-init" pattern) or drive the Tegra DC natively. That is the
> next arc, **JD1** (baton `~/.claude/plans/unaos-jetson-display-BATON.md`).

1. **Nested-hub descent** (shared `drivers/xhci/mod.rs`, additive; the hub FSM is dead code under
   the QEMU suites, so this cannot regress x86/Pi4). `enumerate_downstream` now detects a downstream
   device that is itself a hub (device class `0x09`) and pushes its slot into `hubs_pending`, so the
   next `service_hubs` pass brings it up and descends another tier — mirroring the root-port `HUB
   DETECTED` push. `DeviceSlot` gains `route_string`/`route_depth`; `bring_up_hub` extends the route
   for each child (`route | (port << (4·depth))`, `depth+1`) with a 5-tier cap (the xHCI Route String
   is 20 bits = 5 nibbles). `address_downstream` programs the Slot Context DW2 Transaction Translator
   (TT Hub Slot ID / TT Port Number) for Low/Full-Speed children — the immediate parent hub is the TT
   for the common single-level-HS-hub topology; HS/SS children keep DW2 = 0, so the working VIA-hub
   HS path is byte-unchanged. Root devices leave `route_*` at 0 (addressed by the root FSM), cleared
   in `reset_soft_state`/`new` for recycled-slot safety.
2. **Full-Speed EP0 Evaluate-Context** (`drivers/xhci/mod.rs`, `#[cfg(feature="tegra")]`,
   const-toggle `JB10_FS_EVAL_CTX`, default on; **HYPOTHESIS — verify on the bench**). The JB9 baton
   framed port 7 as "needs a fresh port reset", but the serial refutes that: the babble→recover path
   *already* does DISABLE_SLOT + fresh port reset + re-ADDRESS at the correct MPS0=64 — and the FS
   device then goes **silent** (dev-desc watchdog-times-out, PORTSC still `0x603` connected). The
   device responds at MPS0=8 (it babbles = it sent data) but not after the tear-down churn. So JB10
   adopts Linux `xhci_check_maxpacket`: for a Tegra FS root device, read the first 8 bytes (one
   packet, no babble), learn `bMaxPacketSize0`, patch EP0 MPS0 **in place** via an Evaluate Context
   command (TRB type 13, Add-flag A1, EP0 copied from the *output* context), then read the full
   descriptor — all on the same slot, no DISABLE_SLOT, no reset. Deferred to `service_enum`
   (`fs-mps-learn` stage, main-loop context where `sync_control`/`run_command_sync` are safe, never
   inside `poll_events`). On any failure it falls back to the shared babble→recover path. Non-tegra
   builds are byte-identical (the whole path is `cfg(tegra)`; `begin_device_descriptor` collapses to
   the prior `request_device_descriptor` call). ⚠ A review pass caught the Evaluate-Context source
   offset (the output DeviceContext has no Input-Control prefix, so EP0 is at `1·CTX_WORDS`, not
   `2·CTX_WORDS`) — fixed before commit; the wrong offset would have submitted a null-ring EP0 that
   the strict Tegra FW rejects (code 17), silently defeating the lever.
3. **Direct-root keyboard demo** — no code change. The path already exists end to end (root device →
   `poll_events` class-detect → `configure_hid_endpoints` → `keyboard_state` 1→2→3 → `keyboard_armed`
   → `:: tegra: JB2b — keyboard ARMED (slot, root port) -> PASS ::`, then `kbd_pump_body` prints
   `:: tegra: JB2b — KEY '<c>' ::`). Item 2 improves the odds for a Full-Speed root keyboard on the
   Tegra FW. Bench procedure: plug a USB keyboard directly into an Orin root port (no hub) and boot;
   watch for `keyboard ARMED -> PASS` then a `KEY` line per keystroke.
4. **Inherit-path housekeeping** (`xusb_tegra.rs` + `main.rs`, tegra-only, zero x86/Pi4 blast radius).
   `JB9_PROBE` defaults **false** now the verdict is in — it silences the diagnostic suite
   (`jb9_fw_alive`, `jb9f_inherit_run_probe`, the `jb9_fw_sid_view`/`jb9_ring_scan`/`jb9_stream_dump`
   pump-window captures). It does **not** touch the working recipe: the JB9g no-HCRST takeover and
   JB9i slot eviction gate on `JB9G_NO_HCRST`, and `jb5_bar2_route` (load-bearing) gates on
   `JB5_PROBE` — both stay true. Two compile-time tripwires
   (`const _: () = assert!(!(JB4_ALLOW_PG_CYCLE && JB9G_NO_HCRST))` and the `JB5_RUN_E_REPLAY` twin)
   make the two firmware-destroying levers un-co-enable-able with the inherit recipe: a wrong pairing
   now fails the build, not a boot. The `main.rs` JB4 revival block is wrapped in `if !jb9h_skip` for
   symmetry with the JB3 chain. The forensic kit is **kept, not deleted** — flip `JB9_PROBE` back to
   `true` at the next bench when a failed downstream enumeration needs the telemetry; retiring the
   dead JB3/JB4/JB5 chain code is a separate scoped cleanup arc (it spans `bpmp_tegra`/`smmu_tegra`).

**Build note:** with `JB9_PROBE=false` the optimizer prunes the dead `if JB9_PROBE` diagnostic call
sites, so `esp-jetson` `kernel.elf` is **~242 KB / ~90 `tegra:` strings** (down from ~257 KB / ~100–140
with the probes on) — this is the intended shrink, **not** a broken/virt-clobbered build; the corrupt
RED LINE remains ~355 KB.

**Known limitations (follow-ups, not regressions):** (a) a *normal* hot-unplug of a root port hosting
a nested hub tree tears nothing down (the disconnect handler only logs) so the subtree's slots/contexts
leak — pre-existing behaviour for tier-1 too, bounded, no UAF, matching the codebase's forget-don't-free
model; the *recovery* path does cascade-dispose correctly. (b) TT attribution is correct only when every
intermediate hub above a LS/FS device is High-Speed (single-level is the target); a LS/FS device below a
non-HS intermediate hub is not handled. (c) a SuperSpeed device *behind* a USB3 hub is mis-speeded
(`reset_downstream_port` decodes LS/HS/FS only, no SS) — not needed for the keyboard/mouse demo.

### JD1 — first pixels: inherit the firmware's live scanout framebuffer (QEMU-inert, ⏳ METAL-PENDING)

JM7 established the block: the panel is dark not because the display is off but because NVIDIA's UEFI
publishes its GOP in **`BltOnly`** mode — no CPU-linear framebuffer, so `BootInfo::framebuffer_addr == 0`
and fbcon stays inert — even though the firmware's display engine is very much alive and scanning out a
framebuffer from DRAM (the panel holds the last frame at 1920×1200). JD1 lights UnaOS's own boot console on
that panel by **inheriting** the firmware's live scanout rather than re-initialising the pipeline (the
JB6→JB9 "inherit, don't re-init" lesson, applied to display).

**The decisive finding (edk2-nvidia source, cross-checked against mainline Linux `drm/tegra`):** the GOP is
`BltOnly` *on purpose*. The Orin's `SocDisplayHandoffMethod` defaults to **SIMPLEFB**, under which the
firmware deliberately withholds a linear GOP surface and instead hands the framebuffer off **through the
device tree**. MB2/TegraBL allocates the scanout as a fixed DRAM carveout (`CARVEOUT_DISP_EARLY_BOOT_FB`)
that the DCE (the RISC-V ucontroller owning nvdisplay) scans out; at ReadyToBoot the UEFI display driver
writes a `compatible = "simple-framebuffer"` node into the FDT it exposes — geometry (`width`/`height`/
`stride`/`format`) on the node, and the **physical** base/size in the node's `memory-region` reserved-memory
`reg`, with `iommu-addresses = <&dcN base size>` declaring the display-IOMMU **identity** map (so the reg PA
equals the DC's scanout IOVA). The bootloader already captures that FDT into `BootInfo::dtb_addr`, so the
live scanout PA is sitting in a DTB the kernel can walk. This is a strictly better inherit path than reading
the nvdisplay window register (which would be an SMMU IOVA, double-buffered, and behind a possibly-gated
block): **a pure RAM walk — no display MMIO, no SMMU translation, no active/assembly hazard, no
EL3-fatal-touch risk.**

**Implementation (all `cfg(feature = "tegra")` → non-tegra x86/`virt` builds are byte-identical; QEMU never
compiles `tegra`, so this is inert in every regression):**
- **`fdt_tegra::nvdisplay_simplefb`** resolves the handoff: finds the first non-`disabled`
  `simple-framebuffer` node, reads `width`/`height`/`stride`(bytes)/`format`(string), follows
  `memory-region` → reserved-memory `reg` (2 addr + 2 size cells) for the physical base+size. `jd1_dump` is
  the human-readable twin (prints every `simple-framebuffer` node and every `fb`/`framebuffer`/`display`
  reserved-memory carveout), so a bench boot is self-diagnosing even when the strict resolver rejects a node.
- **`display_tegra::jd1_survey`** maps the `format` string to a `FrameBuffer` layout (`"x8r8g8b8"` →
  in-memory `[B,G,R,X]` = UnaOS `Bgr`; `"x8b8g8r8"` → `Rgb`), converts the byte `stride` to the pixel
  `FrameBufferInfo::stride`, sanity-gates the result (DRAM base ≥ `0x8000_0000`, sane geometry, carveout
  covers the visible image), and prints the `:: tegra: JD1 — scanout: base=… size=… WxH stride=…B fmt=… ::`
  verdict. `None` (no handoff / bad geometry) → the boot stays headless, byte-identical to pre-JD1.
- **`mmu_tegra::map_fb_region`** maps the carveout's GiB span Normal-WB into **both** the live EL2 `L1` and
  the EL1 twin `L1_EL1` (cleans the edited descriptors to PoC; `tlbi alle2` for the active EL2 regime; the
  EL1 twin is picked up by the JM6 drop's own `tlbi vmalle1`), so the panel keeps working across the
  EL2→EL1 drop. Idempotent — a GiB already mapped by `build_l1` is confirmed, not re-written; it refuses
  GiB 0/1 (Device/SYSRAM) and out-of-range bases.
- **`main.rs::tegra_early_stop`** (right after the JM7 report): survey → map → `jd1_test_pattern` (eight
  colour bars + a bright frame, so a wrong stride shears the bars and a wrong format swaps blue↔red) →
  `fbcon::init` on the inherited scanout. fbcon is *not* detached on the tegra path, so from here every
  `serial_println!` (JB1a … JM4 … and the EL1 CAPSTONE, across the JM6 drop) also paints onto the panel.
  CPU-write → scanout coherency rides fbcon's existing damage-tracked `flush_range` → `dc cvac` (the
  Pi-HVS recipe — the DCE does not snoop the CPU cache), valid on Normal-WB. The shared renderer
  (`video/framebuffer.rs`/`fbcon.rs`/`screen.rs`) is **unchanged** — JD1 only feeds it an address+geometry.

**DC-register fallback (default OFF).** For the case where the firmware published no simple-framebuffer node
into the DTB we received, `display_tegra::jd1_dc_survey` (behind `const JD1_DC_PROBE = false`) is a read-only
sweep of the nvdisplay window registers. Register map, cross-checked against mainline `drm/tegra`
`dc.h`/`hub.c` (register numbers are **dword** indices, byte = index≪2): the display block is
`display@13800000` (compatible `nvidia,tegra234-display`, ~0xEF000, inside the GiB-0 device window), heads at
`0x13800000 + n·0x10000` (n=0..3; the one bench-confirm number, T194-derived), per-window aperture at
`head + 0x2800 + 0xC00·i` with `WIN_OPTIONS`(WIN_ENABLE bit30) `+0x600`, `WINDOWGROUP_SET_CONTROL`(OWNER)
`+0x608`, `COLOR_DEPTH` `+0x60c`, `SIZE` `+0x614`, `CROPPED_SIZE` `+0x618`, `PLANAR_STORAGE`(stride/64)
`+0x624`, `START_ADDR` `+0x700`, `SURFACE_KIND`(0=pitch) `+0x72c`, `START_ADDR_HI` `+0x734`. The read base is
an SMMU IOVA with **bit 39 a GPU sector-swizzle flag to mask**. It is default-off because the DTB path is
safe + primary and touching a *powergated* display block would be EL3-fatal (the JX1 lesson) — the panel is
lit so it is *believed* powered, but the DTB path proves pixels without betting on that. It touches only
plain config registers within the block's own decoded aperture (never the read-to-clear status region).

**Status — ✅ METAL-CONFIRMED (2026-07-08, attended bench; Peter at the Orin, DP→HDMI monitor).** The
firmware DID publish the SIMPLEFB handoff into the FDT we captured: `JD1 — simple-fb /chosen/framebuffer:
1920x1200 stride=8192 fmt='x8r8g8b8'` → `resv /reserved-memory/framebuffer@2,79E00000 reg[0x2 0x79e00000 0x0
0x960000]` → `scanout: base=0x279e00000 size=0x960000 1920x1200 stride=8192B fmt=x8r8g8b8 (Bgr) sane=true` →
`panel LIVE`. The scanout base is in GiB 9 (already RAM-mapped — `map_fb_region` confirmed it) and the
carveout size `0x960000` = exactly `8192×1200`. **On the panel:** the colour-bar test pattern rendered
pixel-correct — clean vertical bars (black·blue·green·cyan·red·magenta·yellow·white), a crisp full-frame
border, correct colours (blue 2nd / red 5th → the `x8r8g8b8 → Bgr` decode is right; a swap would trade
blue↔red and cyan↔yellow), no shear (stride right), full-screen (base/geometry right) — then fbcon painted
the whole boot log + `CAPSTONE COMPLETE` across the EL2→EL1 drop. UnaOS's first deliberate, pixel-correct
frame on the Orin. A 3 s hold (`JD1_TEST_PATTERN_HOLD_SECS`, a `CNTPCT` busy-wait) keeps the pattern legible
before the console takes the screen; set it to 0 to skip. `UNAOS_TEGRA=1 ./arroyo check` green both arches;
`./arroyo test` (x86) + `test-arm` (aarch64 virt) byte-green; `esp-jetson` `kernel.elf` = **250,416 B / 101
`tegra:` strings** (up from JB10's 241,936 B / 90; RED LINE ~355 KB). The DC-register fallback (`JD1_DC_PROBE`)
was never needed — the DTB path carried it. NEXT (JD2): route the inherited USB keyboard to a live shell on
the panel. A blank panel after a correct verdict = wrong base/stride/format/memory-type, **not** "re-init
needed" (do not reset the DC/SOR/DP).

### JD2 — interactive shell on the panel: keyboard → console → shell over the inherited scanout (✅ METAL-CONFIRMED 2026-07-10)

JD1 put pixels on the panel; JB10 armed a USB keyboard whose HID reports land in the shared `pal`
event queue. JD2 joins the two: the Orin's first interactive session, drawn on the inherited scanout
and typed on the inherited keyboard, with **no new hardware touched** — pure software routing over
the JD1/JB10 state.

**Design (all `cfg(tegra)`, all in `main.rs`'s tegra blocks — the shared renderer/console/shell are
called, never edited):**

- `tegra_early_stop` now also seeds `video::WRITER` with the JD1 scanout (the same `{base, len,
  info}` fbcon got) — the front-buffer handle the GUI `Screen` builds over, the x86/pi pattern.
- The JB2b `jb2-kbd` spawn is replaced by **`jd2-console`** → `main.rs::jd2_console_pump`, a
  cooperative EL1 task on the boot-core run queue (spawned pre-drop, dispatched by
  `run_capstone_boot_core` alongside CAPSTONE). It keeps the JB2b discipline: `poll_events` only
  (never the `service_*` pumps — their bounded waits WFI, and the post-drop core has no timer
  wake), busy-poll + `yield_now`, never `sleep_ticks`.
- **Phase 1:** the JD1 boot log holds the panel; the pump polls the xHCI until the **first
  keystroke**. **Phase 2:** `fbcon::detach()` (serial mirror off the panel; serial itself
  unaffected), build the double-buffered `video::Screen` over `WRITER` (~9 MiB back buffer off the
  48 MiB heap), draw the `Console`, and feed every key — including the wake-up key — through the
  shared `handle_key` → `shell::dispatch_command`. Each keystroke repaints only the input line;
  `Screen::flush` cleans the damaged span to PoC (`dc cvac`) once per present — the DCE scans the
  carveout from DRAM and does not snoop, the recipe fbcon already proved on this panel. Every key
  is also echoed to serial (`:: tegra: JD2 — KEY … ::`) so the bench proof rides both channels.
- **Headless boot** (no JD1 handoff → `WRITER` never seeded): the task delegates to the JB2b
  `kbd_pump_body`, so a serial-only bench keeps the exact pre-JD2 `KEY` evidence lines.

**Gate:** `UNAOS_TEGRA=1 ./arroyo check` green both arches; `./arroyo test` (x86) + `test-arm`
(aarch64 virt) green — all JD2 code is `cfg(tegra)`, off in every QEMU build, so non-tegra images
are byte-identical by construction. ⚠ **New size datum:** `esp-jetson` `kernel.elf` = **378,728 B /
105 `tegra:` strings** (up from JD1's 250,416 B / 101). The +128 KB is the console/shell/FAT/font
machinery the linker previously dead-code-eliminated from the tegra image — `dispatch_command` now
being reachable pulls it all in. This is **past the old ~355 KB "red line"**, which was only ever a
clobbered-virt-build heuristic: from JD2 on, validate tegra media by the `tegra:`-string count
(≈105; a virt clobber has ~0), not by size.

**Metal verdict — ✅ METAL-CONFIRMED (2026-07-10, attended bench; Peter at the Orin, this session
flashed the card itself).** Serial (`~/unaos-bench/jetson-serial-2026-07-10-090000.log`): JD1
unchanged (`scanout … sane=true` → `panel LIVE`), keyboard ARMED on **direct root port 6 (slot 4)**,
`JD2 — EL1 console pump task spawned` → post-drop `console pump live`, `CAPSTONE COMPLETE`, then
the first keystroke (0x0a) → `JD2 — console OWNS the panel (Screen back buffer live)`. Peter typed
`help` ⏎ (each key echoed as a serial `KEY` line; the command list painted on the panel — verdict
"it works!"), then `gneiss` ⏎ and more input: **the pump survived vug** — keystrokes kept flowing
after it, no panic/wedge (vug-on-tegra behaviour beyond survival not formally assessed this bench).
The first interactive UnaOS session on the Orin: typed on the inherited keyboard, drawn on the
inherited scanout, dispatched by the shared shell at EL1.

### JD3 — storage behind the hub: real `ls`/`cat` on the panel shell (✅ METAL-CONFIRMED 2026-07-10)

JD2 gave the Orin an interactive shell, but its `ls`/`cat` had no disk behind them (`storage_slot`
stayed 0 — JB10 saw the Alcor reader enumerate behind the hub but never claimed it). JD3 brings the
mass-storage device up, mounts FAT off it, and routes the panel shell's `ls`/`cat` to real files.
The shell↔FAT↔block wiring is already architecture-neutral (`shell::dispatch_command` → `fs::fat::mount`
→ `drivers::block::read_block` → the xHCI BOT pump), so **no per-arch shell code was needed** — the
work is entirely in *when* and *how* the tegra path drives the block device.

**M1 — MSC bring-up in the pre-drop attach window.** `enumerate_downstream` already detects a
hubbed Mass-Storage interface (`parse_msc_config`, added with the rMBP hub-downstream fix `3bee9d6`)
and defers its SCSI bring-up to `service_storage`. JD2's `jb2b_attach` pump ran `service_hubs` /
`service_enum` but **deliberately not** `service_storage`; JD3 adds it. This must happen **pre-drop,
at EL2, while the JM4 timer is live** — `service_storage → bring_up_storage` runs the driver's
heaviest synchronous path (SET_CONFIGURATION, TEST-UNIT-READY, INQUIRY, READ CAPACITY, a sanity
READ(10)), and every stage's BOT/control pump rides `crate::hlt()`, which the *post*-drop timerless
core cannot wake (the JD2/JB2b rule). Once the disk is up it publishes `drivers::block::BLOCK_DEVICE`
and the pump returns. Because a hubbed device enumerates *after* the root ports, the pump now keeps
running for a bounded **storage-settle window** (8 s) once the keyboard is armed — returning the
instant the disk reports ready, or when the window closes (a keyboard-only boot pays the wait once;
`service_storage` is a no-op with nothing pending, so JD2 keyboard-only boots are otherwise
unchanged). Serial evidence: `>>> HUB DOWNSTREAM MASS STORAGE (slot N …) <<<` → `Endpoints Configured
(Slot N). Storage ready.` → `Disk '…' block_size=512 …` → `JD3 — mass storage ready (slot N); panel
shell ls/cat live`.

**M2 — post-drop reads on a timerless core (the crux).** The shell runs at EL1 *after* the JM6
EL2→EL1 drop, and the drop disables the physical timer (`CNTP_CTL=0`) so CAPSTONE can run
cooperatively. But `boot_tegra::drop_to_el1` left `timer::LIVE` reading **stale-true** (`verify_live`
set it at EL2), so `arch::hlt()` — which does `if is_live() { wfi } else { spin_loop() }` — would
**WFI-park the core forever** the first time `ls`/`cat` → `block::read_block` → the BOT pump yielded.
Two changes fix this:

- **`timer::set_not_live()` after the drop** (`main.rs::tegra_early_stop`, tegra-lane): the timer is
  genuinely off, so `hlt()` correctly falls back to a busy spin instead of a wake-less park. Verified
  safe — nothing on the post-drop tegra path relies on `hlt()==WFI` or `is_live()==true` (the boot
  core's drive loop `spin_loop()`s directly; `yield_now` never `hlt()`s; every other `is_live()`
  reader is `baremetal`-gated and not compiled for tegra).
- **`pump_until_bot_done` → wall-clock budget** (shared `drivers/xhci/mod.rs`): a busy-spinning
  `hlt()` makes the old 2000-**iteration** budget expire in microseconds — before a real DMA
  completion. The pump now bounds itself with a `now_cycles`/`hw_wait_budget` deadline (the idiom the
  enumeration FSM already uses), so it is correct whether each `hlt()` waits a tick (x86/Pi/virt,
  pre-drop tegra) or busy-spins (post-drop tegra). This is the exact pattern the Pi's polled EMMC2
  driver already relies on — a free-running counter (`CNTVCT`/`CNTPCT`) keeps advancing with the
  timer *interrupt* off. The change is **arch-neutral** (both primitives are monotonic and
  IRQ-independent on x86 and aarch64) and strictly more robust for every target; it is guarded by the
  x86 `UNAOS_HUBSTORAGE=1 test` and aarch64 `test-arm 22` MISSION regressions (both exercise the BOT
  pump). *This edits the shared xHCI driver — the "xHCI seam" the JD3 brief pre-authorised the jetson
  track to request from the integrator; it is `cfg`-neutral and benefits all arches.*

**M3 — retire the dead JB3/JB4/JB5 revival machinery.** With storage working through the inherit
path, the "revive the halted Falcon" code (JB3 fabric chain, JB4 partition-cycle levers, JB5
UEFI-replay) — dead since the JB9 inherit pivot, gated off by `JB9H_SKIP_CHAIN`/`JB4_ENABLE`/
`JB5_RUN_E_REPLAY`/`JB4_ALLOW_PG_CYCLE` (all const-false on the working boot, so already
optimizer-pruned from the binary) — was removed from source: the `!jb9h_skip` / `JB5_RUN_E_REPLAY`
call blocks in `main.rs` (the live JB1c ungate + JB2c pad power-up kept), and the now-orphaned
functions in `bpmp_tegra.rs` (`jb5_linux_order_ungate`, `jb5_clocks_on`, `jb5_uefi_pg_cycle`,
`jb4_reassert_falcon`, `jb4_powergate_cycle`), `xusb_tegra.rs` (`jb3_fpci_enable`, `jb3_aru_probe`,
`jb3_falcon`, `jb4_falcon_revive`, `xusb_cnr_set`, `jb5_elpg_release`, `jb5_fpci_uefi_and_poll`,
`jb5_settle_witness`, `JB4_ENABLE`, `FALC_CPUCTL`), and `smmu_tegra.rs` (`jb3_probe`,
`jb3_open_stream`, `jb3_install_identity_cb0`, `jb3_mc_sid_fix`, `MC_SID_XUSB_HOSTR`). **Explicitly
KEPT** (still load-bearing on the inherit path): the ⭐ JB9 recipe (`JB9G_NO_HCRST`,
`JB9H_SKIP_CHAIN`, `context::CTX_WORDS`, `JB5_PROBE` + `jb5_bar2_route`); **both** compile-asserts
that make the firmware-destroying levers un-co-enable-able (`JB4_ALLOW_PG_CYCLE`/`JB5_RUN_E_REPLAY`
consts survive to feed them); the shared XUSB register consts (`XUSB_FPCI`, `XUSB_BAR2`, MMU-500
`GR1_OFF`/`CB0_OFF`/`MC_SID_BASE`, `JB3_IDMAP`); the read-only post-attach diagnostics
(`jb3_faults`, `jb3_mc_errs`, `jb3_v3_dump`); the JB5/JB6/JB7 witnesses; and the JB9 forensic kit.
Nothing touching CPUCTL/BOOTVEC or MRQ_PG can be re-enabled without failing the build. (The now-dead
JB2c re-power-up and the JB9b SID levers are out of the JB3/JB4/JB5 remit and left for the seat.)
Net: `bpmp_tegra.rs` −217, `xusb_tegra.rs` −405, `smmu_tegra.rs` −220 lines; behaviour-neutral (the
deleted code was already gated off, and the `tegra:`-string count is unchanged at 107).

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches;
`UNAOS_HUBSTORAGE=1 ./arroyo test 25` → `MISSION SUCCESS` (`storage_slot=2 note='ready'`, no BOT
timeout); `./arroyo test-arm 22` → `MISSION SUCCESS`; `UNAOS_GICV3=1 ./arroyo test-arm 40` →
`CAPSTONE COMPLETE` 6/6; `esp-jetson kernel.elf` links, **107 `tegra:` strings** (JD2 was 105;
validate tegra media by `tegra:`-string count, not size — the JD2 rule; the elf is ~388 KB, the
handful of extra KB vs M1+M2 is optimizer inlining re-balancing after the dead code left, not bloat).

**⚠ Metal is the real verdict — QEMU has no Alcor.** The tegra path never compiles under any QEMU
gate, so the post-drop timerless BOT busy-poll is **metal-unexercised**; QEMU proves only the
arch-neutral BOT-pump change (on x86/virt, where `hlt()` still waits on an interrupt) and that the
tegra image links. The attended-bench risks to watch: (a) hub-MSC **power/timing** on the real Alcor
reader (does its SCSI bring-up complete inside the 8 s settle window?); (b) the wall-clock budget
sizing for a real USB-MSC read latency (bump `hw_wait_budget()`'s BOT multiple if a real read
marginally times out); (c) `set_not_live()` + the busy-poll pump actually completing a read on the
timerless EL1 core. Bench proof = flash, then on the panel shell: `fdisk -l` (geometry), `ls` (the
card's root), `cat <known file>` (its bytes).

**Metal verdict — ✅ METAL-CONFIRMED (2026-07-10, attended bench; Peter at the Orin).** Serial
`~/unaos-bench/jetson-serial-2026-07-10-104357.log`. An SD card in the **Alcor USB reader behind the
hub** enumerated on the retry boot — `HUB downstream slot 5 device … vid=058f pid=6362 (route 0x4 tier
1)` → `>>> HUB DOWNSTREAM MASS STORAGE (slot 5, bulk in 0x82/512 out 0x1/512) <<<` → M1's
`service_storage` ran the SCSI bring-up **in the pre-drop pump**: `Disk 'Generic' 'USB SD Reader'
block_size=512 num_blocks=60800 (29 MiB)` → `READ(10) LBA0 CSW status=Passed residue=0` →
`JD3 — mass storage ready (slot 5); panel shell ls/cat live` (the disk was up well inside the 8 s
settle window, so the pump returned keyboard-armed + storage-ready). Then post-drop, on the panel
shell, `fdisk -l` / `ls` / `cat` read the FAT card — the M2 crux: **synchronous BOT reads completing on
the timerless EL1 core** via `set_not_live()` + the wall-clock `pump_until_bot_done`. Peter's verdict:
**PASS**, and **zero `BOT pump TIMEOUT` lines** across the whole session — the ×3 `hw_wait_budget`
budget was ample for the real USB-MSC read latency. The first real filesystem content on the Orin
panel. ⚠ Bench note confirming the flagged risk: the hub-downstream enumeration of the reader is
**intermittent** — the *first* boot the hubbed LS/FS devices failed (`ADDRESS_DEVICE code 4`, a
`vid=0000` descriptor read, an FS `dev-desc` recovery loop) and the settle window correctly fell
through to `no mass storage within the settle window; proceeding` (graceful, no wedge); a re-seat +
power-cycle brought the Alcor up cleanly. So the JD3 code path is solid; the residual variability is
hub-MSC power/timing on the real reader (a direct-root USB stick sidesteps it entirely).

### JD4 — read-side FAT navigation on the panel shell + the last dead-lever retirement + screen-on-boot (✅ METAL-CONFIRMED 2026-07-10)

JD3 gave the panel shell a real disk but only a flat root: `ls` listed the root, `cat` took a bare
root filename. JD4 is the READ-side navigation arc (the write path is deliberately deferred to a
future JD5 — pi4's F3 namespace-lock arc is about to churn `fat.rs`, and a jetson write path would
both collide with and want those locks), plus two leftovers the seat blessed: the dead JB2c/JB9b
levers and JD2's screen-on-boot polish.

**M1 — `ls <dir>` / `cd` / `pwd` / `cat <path>` (`5ca6e28`, arch-neutral).** One seat-granted,
purely additive read helper in `fat.rs`: `pub fn read_dir(first_cluster)` — the public face of the
existing `read_root`/`read_dir_chain` walkers; cluster `0` means the root (the value a
subdirectory's `..` entry stores when its parent is the root, and the FAT16 fixed root's
convention). Read-only, takes NO lock (F3 may revisit read-side locking); placed in the read
section away from the mutation code F3 will churn; no existing line touched. Everything else is
`shell.rs`: the cwd lives as a **normalized, canonical absolute path string** (`/DIR/SUB` in the
on-disk 8.3 spelling; `None` = root, no heap until the first `cd`), **re-resolved from the root on
every command** — a swapped or remounted card can never leave the shell holding a stale chain head;
the worst case is an honest `-ENOENT`. `normalize_path` folds `.`/`..`/`//`/absolute joins
lexically (`..` never climbs above root); `resolve_path` walks components via `read_dir` with
case-insensitive 8.3 matching and returns errno-tagged errors that are always printed, never
swallowed (`-ENOENT`, `-ENOTDIR`, `-EISDIR`, `-EIO`). `ls [dir]` lists the cwd or any
absolute/relative path (an `ls` of a plain file prints its one table line — the DOS idiom);
`cd [dir]` canonicalizes, verifies it is a directory, stores + echoes the canonical path (no arg =
root); `pwd` prints it; `cat <path>` resolves a full path (`cat DOCS/README.TXT`) then reads via
the unchanged bounded `read_file`. The shell stays arch-neutral — the same commands work on x86 and
both aarch64 targets; LFN entries are skipped (short names only), exactly as before.

**M2 — the dead JB2c/JB9b levers retired (`436d7ef`, behaviour-neutral).** The two lever groups
JD3's M3 explicitly left ("JB9/JB2c-named, not JB3/4/5"): `jb2c_padctl_powerup` +
`jb2c_usb2_trk_clk` (the pre-inherit pad re-power-up — on the JB9g/h inherit path the JB6 shim
keeps UEFI from tearing the pads down, and the `main.rs` call was gated on `!JB9H_SKIP_CHAIN` =
never) and `jb9b_ao_sid_fix` + `jb9b_accept_bypass_sid` (the SID-mismatch levers, dead behind the
same inherit gate AND `JB9_PROBE=false`; JB9f proved the inherited fabric passes the FW's DMA
as-is). Their orphaned private helpers went too: the padctl register consts + `pr32`/`pw32` +
`poll_trk_completed` (`xusb_tegra.rs`), `CLK_USB2_TRK` (`bpmp_tegra.rs`), and the smmu `wr` +
TLB-sync consts (`smmu_tegra.rs`). **KEPT, untouched:** the ⭐ JB9 recipe, BOTH
firmware-destroying-lever compile-asserts (their guard consts survive to feed them), the read-only
diagnostics, and the JB9 forensic kit. Net −313 lines; `JB2c`/`JB9b` strings verified absent from
the linked elf. The pre-inherit pad-power-up recipe (Linux `tegra186_utmi_*_power_on` for tegra234)
lives in the git record at JD3 and earlier if a non-inherit boot path ever returns.

**M3 — screen-on-boot (`195ab88`, tegra-only).** JD2 held the fbcon boot log on the panel until a
blind first keystroke. `jd2_console_pump`'s phase 1 is now bounded: the console takes the panel at
the **first keystroke OR a ~8 s CNTPCT wall-clock deadline**, whichever comes first (free-running
counter — the JD3 timerless mechanism; the post-drop EL1 core has no timer IRQ, so no tick-based
wait is possible). 8 s is long past the CAPSTONE stragglers, so the takeover cannot race a late
fbcon paint — the reason JD2 could not simply draw at task start (that would also have erased the
JD1 boot-log demo). A keystroke inside the window keeps the exact JD2 behaviour (fed through, not
swallowed); the timeout path draws the banner + prompt and logs
`:: tegra: JD4 — console OWNS the panel … screen-on-boot (no key, ~8 s) ::`. Headless boots
(WRITER unseeded) still delegate to `kbd_pump_body` — the JB2b serial evidence contract holds.

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches;
`UNAOS_HUBSTORAGE=1 ./arroyo test 25` → `MISSION SUCCESS` (run because M1 touches the shared
`shell.rs`/`fat.rs`); `./arroyo test-arm 22` → `MISSION SUCCESS`; `UNAOS_GICV3=1 ./arroyo test-arm
40` → `CAPSTONE COMPLETE` 6/6; `esp-jetson kernel.elf` links, **108 `tegra:` strings** (the JD4
count: −9 retired JB2c/JB9b lines +… net of the POLISH-1/2 merges the branch rebased onto; validate
by count, not size — the elf is ~452 KB with the polish-era console/vug machinery linked).

**Metal verdict — ✅ METAL-CONFIRMED (2026-07-10, attended bench; Peter at the Orin; serial
`~/unaos-bench/jetson-serial-2026-07-10-135751.log`).** Peter's verdict: **PASS**, all three
milestones in one session across three boots:

- **M3 — 3/3 boots**: the panel console took over ON ITS OWN each boot (`:: tegra: JD4 — console
  OWNS the panel (Screen back buffer live); screen-on-boot (no key, ~8 s) ::`), after CAPSTONE 6/6,
  zero fbcon races.
- **M2 — every boot**: zero `JB2c`/`JB9b` serial lines; keyboard + storage enumeration unaffected.
- **M1 — boot 3** (a **FAT16** card — `UNAOSRW`, the 29 MiB pi4 fixture card with a fresh
  `DOCS/README.TXT`, in the Alcor reader behind the hub, slot 5): the full navigation sequence on
  the panel — `fdisk -l` → `ls` (root: `<DIR> DOCS` + the pi4 fixtures) → `cd docs` → `ls` →
  `cat readme.txt` → `pwd` → `cd ..` → `cat /docs/readme.txt` → honest-error probes `cd nosuch`
  (`-ENOENT`) and `cat docs` (`-EISDIR`). Bonus proofs beyond the QEMU gates: the whole sequence
  was typed **lowercase** (case-insensitive 8.3 matching on silicon) and the card is FAT16 (the
  fixed-root → subdirectory-cluster-chain leg of `read_dir`, which the FAT32 QEMU images don't
  exercise on tegra).

⚠ Bench reconfirmed the JD3 intermittency datum, twice: boots 1–2 had the storage device on hub
route 0x4 read `vid=0000` (failed descriptor) and the settle window fell through GRACEFULLY each
time (`no mass storage within the settle window; proceeding` — the shell still came up, reporting
no disk honestly). Boot 3 with the reader re-seated came up clean. Also learned: the Orin boot
stick itself did not surface as the block device on this bench — plan on a SEPARATE data
card/reader for tegra storage benches (the pi4-style boot-disk read is not the tegra pattern).

### JD5 — the write path: create / edit / delete files from the panel shell (✅ METAL-CONFIRMED 2026-07-10)

JD4 made the panel navigable read-only. JD5 makes the Orin a machine you can DO WORK ON: `touch`,
`write`, `append`, and `rm` from the shell, through the SAME F3-locked FAT stack the U9/U10/U11
syscalls and the QEMU fixtures prove. The arc completes the panel story: first pixels (JD1) → first
keystroke (JD2) → first disk read (JD3) → first navigation (JD4) → first write (JD5).

**Design — why the write path rides `fat.rs` directly, not the `SYS_OPEN`/`SYS_WRITE` syscall layer.**
The brief allowed either the syscall path (preferred where reachable) or the `fat.rs` public mutation
API (where not). The syscall path is NOT reachable from the kernel shell: `SYS_OPEN`/`SYS_WRITE` are
EL0/ASID-keyed and dispatched from the SVC handler in the out-of-lane `arch/aarch64/syscall.rs`, and
the kernel shell runs at **EL1 as ASID 0** — on the tegra post-drop core `TTBR0_EL1[63:48] = 0` (the
drop loads a bare table PA with no ASID bits; the shell never switches TTBR0 to a user slot). So the
shell rides the same `fat.rs` PUBLIC entry points the U9/U10/U11 syscalls call — `create_in_root`,
`find_located`, `write_grow`, `delete_located` — and **`fat.rs` stays call-never-edit this arc**
(pi4's K1 arc owns its mutation concurrently; JD5 only CALLS the existing public API under its
existing lock contracts).

**Principal — the kernel shell IS ASID 0, the public principal.** By U6's existing rule an ASID-0
`O_CREAT` is always PUBLIC (no owner row — ASID 0 is the shared/boot window, never gen-fenced, never
torn down, so it cannot be a private owner). Shell-created files are therefore plain public FAT
files. The shell does not — and cannot without an out-of-lane `pub` accessor — consult the U6
`OWNED_FILES` ACL, which lives entirely on the SVC `sys_open` path; that is correct, because the
panel shell is the local trusted operator console, the same trust level as the shared boot window.
(A future arc that runs EL0 tasks and returns to the shell must re-establish ASID 0 before shell FAT
ops; today the shell is cooperative EL1 and never installs a user-slot TTBR0.)

**Scope — root-directory only.** `create_in_root`/`find_located` operate on the root directory only,
and `fat.rs` is call-never-edit, so a target whose parent is a subdirectory is an honest `-ENOTSUP`
(a subdirectory create needs a future `create_in_dir`). Bare names resolve against the cwd; `.`/`..`
normalize lexically first; only a root parent is writable. This is the one capability JD4's read-side
navigation has that JD5's write side does not — deliberately, to stay within the call-never-edit
contract while pi4's F3/K1 churns the mutation code.

**M1 — `touch` + `write` (`3a143f5`, arch-neutral).** `touch <path>` creates a 0-length root file if
absent (idempotent). `write <path> <text>` is create-or-TRUNCATE + store the exact bytes: a truncate
of an existing file is `delete_located` (free chain + `0xE5`) then `create_in_root` then `write_grow`
from offset 0 — the only create-or-truncate reachable through the PUBLIC API (there is no in-place
shrink primitive, and the directory-field publisher is private). The existing `write <lba> <byte>`
raw-block command is preserved byte-identically for its exact 2-numeric-arg shape; any other shape is
the file write (text = rest of line, whitespace-collapsed like `echo`); a numeric filename stays
reachable as `/NAME`.

**M2 — `rm` + `append` (`dfaf180`, arch-neutral).** `append <path> <text>` opens, seeks to EOF, and
grows via `write_grow` (allocate + zero-fill + chain, directory `size` published LAST), creating the
file if absent (like `>>`). `rm <path>` (alias `del`) is `delete_located` — mark the dir slot `0xE5`
FIRST, then free the chain (all FAT copies), the crash-safe order `fat.rs` guarantees; directory →
`-EISDIR` (removal out of scope this arc), absent → `-ENOENT`.

**M3 — safety rails + `sync` (`2531209`).** Three properties, made explicit:
- **Bounded.** `block::write_block` rides the SAME JD3 wall-clock BOT pump as reads (`write_block` →
  `storage_write10` → `scsi_write10` → `bot_transfer(Out)` → `run_bot_stage` → `pump_until_bot_done`,
  a `now_cycles`/`hw_wait_budget×3` deadline). A stalled USB write times out to `BlockError::Io` →
  `FatError::Io` → an honest console error; it never WFI-parks the timerless EL1 core. This is the
  load-bearing check for the Orin's storage-is-a-USB-reader-that-stalls reality (JD3/JD4 benches) —
  verified in the driver, not assumed.
- **Consistent.** Each `fat.rs` step is atomic under F3's `FAT_MUTATION`/`DIR_MUTATION` locks, so a
  mid-sequence failure leaves the volume consistent: a failed grow keeps the OLD (smaller) size (size
  published last); a failed `rm`/truncate leaves lost clusters (benign, chkdsk-reclaimable), never an
  aliasing or torn volume.
- **Write-through.** `write_block` is synchronous (BOT WRITE(10) / polled SD CMD24 complete before the
  command returns — no write-back cache), so every command is already durable when it returns; `sync`
  is the honest no-op confirmation.

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches;
`UNAOS_HUBSTORAGE=1 ./arroyo test 25` → `MISSION SUCCESS` (shared `shell.rs` guard); `./arroyo
test-arm 22` → `MISSION SUCCESS`; `UNAOS_GICV3=1 ./arroyo test-arm 40` → `CAPSTONE COMPLETE` 6/6;
`esp-jetson kernel.elf` links, **108 `tegra:` strings** (unchanged from JD4 — the shell-write strings
carry no `tegra:` token; validate media by count, not size). The write PRIMITIVES themselves already
run headless — the `el0-u10create`/`el0-u10delete`/`el0-u11close` fixtures exercise the identical
`create_in_root`/`write_grow`/`delete_located` on a FAT image; JD5's shell arms are thin glue over
them, invoked only on interactive input (the boot/test path is unperturbed). A headless demo of the
SHELL write path is not cleanly reachable in-lane (the shell dispatches only on a keystroke, and tegra
never runs in QEMU), so the shell-level verdict is attended-pending, exactly as JD2/JD3/JD4.

**Metal verdict — ✅ METAL-CONFIRMED (2026-07-10, attended bench; Peter at the Orin; serial
`~/unaos-bench/jetson-serial-2026-07-10-165211.log`). Verdict: PASS** — the whole write battery on
real silicon, across two boots, on the FAT16 `UNAOSRW` card (29 MiB / 60800 blocks, in the Alcor
`USB SD Reader` behind the hub, slot 5; enumerated cleanly on BOTH boots — no `vid=0000` intermittency
this bench):

- **The money shot — write-through durability across a power cycle.** Boot 1: `write hello.txt hello
  from orin` (create), `cat hello.txt` (read back), `append hello.txt and from peter` (grow),
  `cat hello.txt` (both). **Power-cycle.** Boot 2: `cat hello.txt` → the content **survived** — the
  first file written on the Orin panel to persist across a reboot. Write-through durability proven on
  the real xHCI USB write path.
- **Delete path:** `rm hello.txt` → freed; `cat hello.txt` → `-ENOENT`.
- **Root-only guard:** `write docs/x.txt hi` and `write docs/y.txt …` were both REFUSED with
  `-ENOTSUP`; a follow-up `cat docs/x.txt` confirmed the file was never created, and `ls docs` still
  lists the subdirectory — JD4's read-side navigation is untouched by the root-only write scope.
- **Case-insensitive 8.3 on silicon:** every name was typed lowercase (`hello.txt` created/matched
  `HELLO.TXT`), exactly as JD4.
- **Health:** both boots reached CAPSTONE 6/6 + screen-on-boot; **zero `BOT pump TIMEOUT`, zero BOT
  transfer errors, zero panics/aborts** — the bounded write pump and F3's locks held on real hardware.

⚠ Bench logistics: no dedicated jetson boot stick was on hand, so the rMBP `UNAOS` card was repurposed
as the Orin boot stick (its x86 ESP overwritten with the aarch64 JD5 ESP) — the rMBP track must
re-flash its own boot media before its next bench. The FAT16 `UNAOSRW` (the pi4 fixture card) served
as the tegra data card, as in JD4.

### JD6 — the write path reaches the whole tree: subdirectory writes (✅ METAL-CONFIRMED 2026-07-11)

JD4 made the whole tree *navigable* (read); JD5 made the *root* writable; JD6 closes the gap:
`touch` / `write` / `append` / `rm` in ANY directory the shell can `cd` into. The panel becomes a
workstation you can *organize*, not just a flat scratchpad. The read side already resolved subdir
paths (`resolve_path`); JD6 gives the write side the same reach.

**The seam — a seat-granted narrow additive `fat.rs` exception.** JD5 was root-only *because*
`fat.rs`'s public mutation API (`create_in_root` / `find_located`) hard-codes the root directory, and
`fat.rs` mutation is the pi4-K1 lane (call-never-edit for this track). JD6 needs a dir-aware entry
point, so — per the round-6 seat coordination (ccd, GATE-0) — the seat granted a narrow ADDITIVE
exception, the same shape as JD4's `read_dir` grant: **two new public wrappers, zero edits to any
existing function, placed adjacent to their root twins:**
- `locate_in_dir(first_cluster, name)` — `first_cluster == 0` ⇒ `find_located` (root), else the
  existing private `locate_in_dir_chain` (a read-only bounded directory walk, no lock).
- `create_in_dir(first_cluster, name, attr)` — `0` ⇒ `create_in_root`, else the existing private
  `free_slot_in_dir_chain` + a **verbatim** copy of `create_in_root`'s `with_dir_lock` slot-write
  RMW (both sites cross-referenced "twin — keep in sync"). It rides `DIR_MUTATION`/`FAT_MUTATION`
  exactly as the root twin: the free-slot SCAN stays outside the lock, only the sector RMW inside;
  it allocates no clusters and touches no FAT. Nothing else in the write path needed a `fat.rs`
  change — `delete_located`/`write_grow` already take `(dir_lba, dir_off, first_cluster)` and were
  parent-agnostic.

**Principal — unchanged.** Subdirectories don't change the principal: the shell is still EL1 ASID 0,
the PUBLIC principal, and subdir creates are plain public FAT files (the U6 owner ACL still lives
only on the out-of-lane SVC `sys_open` path; the trusted local console does not consult it — §JD5).

**Scope — the whole tree, with honest edges.** `resolve_write_target` normalizes the path against
the cwd (`.`/`..` collapse lexically), then walks to the PARENT directory via the read-only
`resolve_path` and returns `(parent_first_cluster, leaf, parent_canon)` (root ⇒ cluster 0). The
error map is honest and non-hanging:
- parent is a plain file → `-ENOTDIR`; a missing parent → `-ENOENT` (both surface from `resolve_path`);
- the root itself as a target → `-EISDIR`;
- a FULL directory (no free slot) → `-ENOSPC` — **extending a subdirectory's cluster chain is out of
  scope this arc** (the twins add a slot but never grow the directory chain), exactly as the root has
  always been;
- a directory target for `rm` → `-EISDIR`: **directory removal (`rmdir`) stays out of scope** (it needs
  emptiness + `.`/`..` handling and a `fat.rs` primitive this track does not have).

**M1 — subdir write plumbing + `touch` (`446b986`).** The two `fat.rs` wrappers + `resolve_write_target`
+ `fs_touch` rewired through `locate_in_dir`/`create_in_dir`. `touch DOCS/NOTE.TXT` creates in a
subdirectory; success echoes the canonical absolute path (`/DOCS/NOTE.TXT`).

**M2 — `write` (create-or-truncate) in subdirs (`a3bc06a`).** `fs_write` routes through the dir-aware
twins; create-or-truncate semantics unchanged (truncate = delete chain + fresh 0-length entry + grow).
The raw `write <lba> <byte>` block command is untouched (dispatched separately, before `fs_write`).

**M3 — `rm` + `append` in subdirs; retire `resolve_root_name` (`2e9ca1b`).** `fs_append`/`fs_rm` routed
the same way, completing the set. With the last consumers converted, the JD5 root-only resolver
`resolve_root_name` is removed; the module DESIGN NOTE's scope paragraph is updated to the whole-tree
reach and the honest error map.

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches;
`./arroyo test-arm 22` → `MISSION SUCCESS`; `UNAOS_GICV3=1 ./arroyo test-arm 40` → `CAPSTONE COMPLETE`
6/6; `UNAOS_HUBSTORAGE=1 ./arroyo test 25` → `MISSION SUCCESS` (shared `shell.rs` guard); `esp-jetson
kernel.elf` links, **108 `tegra:` strings** (unchanged — the subdir-write strings carry no `tegra:`
token; validate media by count, not size). As in JD2–JD5 the SHELL write path is not headless-reachable
in-lane (the shell dispatches only on a keystroke, and tegra never runs in QEMU), so the shell-level
verdict is **attended-pending**; the write PRIMITIVES the twins call are the same F3-locked
`create_in_*`/`write_grow`/`delete_located` the U9/U10/U11 fixtures already exercise headless.

**Metal verdict — ✅ CONFIRMED (attended bench, 2026-07-11 — PASS, panel-observed).** The subdir
money-shot ran on the round-6 bench, on the JB1f-fixed kernel (`e074518` tip; the JD6 code itself
was blocked from benching by the §JB1f crash until that fix landed): the bench card
[`jd6-bench.md`](../../../../unaos/scripts/jd6-bench.md) ran to completion on the FAT16 `UNAOSRW`
card's pre-existing `DOCS/` subdirectory, including the write → power-cycle → `cat` durability leg.
Attending-operator verdict: **pass 100%**. ⚠ Same evidence caveat as the §JB1f verdict: the
host-side serial capture failed mid-bench, so the verdict is the attended panel observation (the
JD6 card's checks are all panel-visible); no replay log exists for an mbench assert.

**Replay evidence DOES exist for the write path — from the benches after JD6 (located 2026-08-25).**
The JD5/JD6 caveat above is about *those two* benches and has been read since as "FAT write was never
exercised on Orin", which is false. Once the shell mirrored its output to serial as `:: tegra: JD2 —
OUT | … ::`, three later attended benches captured the whole write path on real silicon, and these
are the files to cite instead of re-running the argument:

- `~/unaos-bench/jetson-serial-2026-07-13-133055.log` — `:1306` `wrote 9 bytes to /a.txt (9 bytes)`;
  `:1354` `appended 9 bytes to /a.txt (18 bytes)`; `:1392` `wrote 5 bytes to /b.txt (5 bytes)`;
  `:1442` `wrote 11 bytes to /c.log (11 bytes)`; `:5394` `removed /A.TXT (1 cluster(s) freed)`.
  **This log also carries the power-cycle leg on the wire**: `/a.txt` is written and appended to 18
  bytes in the first boot, three MB1 re-boots follow (`:1654`, `:2564`, `:3890`), and the post-reboot
  `ls` at `:5150` and `:5179` still lists `18  A.TXT` — the durability money-shot, replayable.
- `~/unaos-bench/jetson-serial-2026-07-14-101517.log` — subdirectory writes and the `rm` guards:
  `:3827` `wrote 5 bytes to /DOCS/a.txt (5 bytes)`; `:3955` `wrote 7 bytes to /DOCS/SUB/c.txt
  (7 bytes)`; `:4029` `rm: /DOCS: is a directory (-EISDIR)`; `:4097` `rm: -r /: cannot remove the
  root directory (-EBUSY)`; `:4199` `removed /SOLO.TXT (1 cluster(s) freed)`.
- `~/unaos-bench/jetson-serial-2026-07-15-092500.log` — the `cp`/`mv` arcs on top of the same path,
  e.g. `:1643` `wrote 8 bytes to /OLD/k.txt (8 bytes)`, `:2275` `wrote 5 bytes to
  /MDST/MSRC/stale.txt (5 bytes)`.

Every line above carries the `tegra:` prefix, i.e. the tegra console path on Orin silicon. Note the
lookup hazard that hid this: these are bench-root `~/unaos-bench/jetson-serial-*.log` files, **not**
`~/unaos-bench/capture/` — a sweep scoped to `capture/` finds no FAT-write evidence and will wrongly
conclude the path was never exercised.

### FATDIRS — the `fat.rs` directory-mutation seam: `create_dir` / `remove_dir` (pi4-lane, `cdfe25b`)

JD6 left `mkdir`/`rmdir` explicitly out of scope — its subdir writes reused the existing
`create_in_dir`/`locate_in_dir`/`free_slot_in_dir_chain` walkers, but creating or removing a *directory*
needs new `fat.rs` logic (allocate + initialize a directory cluster with `.`/`..`; verify emptiness
before removal). Because that logic is arch-shared and lock-sensitive, it landed as a **dedicated
pi4-lane arc** (FATDIRS, 2026-07-12) rather than inside a jetson write arc; **JD7's panel
`mkdir`/`rmdir` consumes it call-never-edit**, exactly as JD6's write path rides `create_in_dir`.

**The seam (two public methods + one private helper, ZERO edits to any existing `fat.rs` fn — the JD6
additive-exception pattern):**
- `pub fn create_dir(parent_first_cluster: u32, name: &str) -> Result<(DirEntry, u64, usize), FatError>`
  — `alloc_cluster` (compare-and-claim under `FAT_MUTATION`) a child cluster, `init_subdir_cluster`
  writes `.` (self) and `..` (parent; `0` when the parent is root) into it, then `create_in_dir` links a
  0-cluster DIR-attr (`0x10`) entry in the parent and `write_dir_entry_fields` publishes the child
  cluster (the last write). Returns the parent's entry + its on-disk `(lba, off)` — the `create_in_dir`
  shape, so JD7 can hang a K-lineage ACL row on it. `parent_first_cluster == 0` ⇒ the root, dispatching
  through the same JD6 twins, so it works on the FAT16 fixed-root and FAT32 images alike.
- `pub fn remove_dir(parent_first_cluster: u32, name: &str) -> Result<Vec<u32>, FatError>` — locate,
  refuse a non-directory target and a `first_cluster == 0` root-like entry, verify the target holds
  ONLY `.`/`..` (the `read_dir` walk), then `delete_located` (mark `0xE5` first, then `free_chain`).
  Returns the freed clusters.

**Crash order (fail-safe):** the child is fully initialized before the parent link; a crash leaks a
cluster or leaves a `FstClus==0` entry (the known JD6-ledgered corner), never a live entry over a
cluster that gets freed/aliased. `remove_dir` inherits `delete_located`'s `0xE5`-then-free order.

**Locking:** every sector RMW is SMP-atomic via the existing `FAT_MUTATION`/`DIR_MUTATION` locks, held
only over single-sector RMWs (never widened across a scan or `free_chain` — the F3 span rule). Sound
WITHOUT the syscall `NAMESPACE` lock (the EL1 panel reaches `fat.rs` directly). One honest residual —
`remove_dir`'s emptiness-scan → delete is not atomic vs a concurrent `create_in_dir` into the same
target — is EXCLUDED_BY_SEQUENCING today (no concurrent EL1 FS mutators) and ledgered in
[`SECURITY.md`](../../SECURITY.md) with F3's. **Errno fidelity:** reuses existing `FatError` variants
(a new one would break shell.rs's exhaustive `fat_errno` match) — `-ENOTDIR`/root map to `Unsupported`,
`-ENOTEMPTY` to `IsDirectory`; enriching `FatError` is a JD7-side (jetson-lane) follow-up.

**Tested (QEMU):** `check` both arches + `UNAOS_TEGRA=1 check` green; `kernel8-test 30` = 23 PASS
byte-identical + CAPSTONE 6/6 + all prior witnesses + an uncounted `:: FATDIRS: … PASS [w=0xff] ::`
(the `k1_atr` disk-selftest idiom, fully self-cleaning), zero FAIL; `test-arm 22` MISSION. Zero x86
behavioural change. **Metal:** the attended money-shot rides JD7's Orin panel `mkdir`/`rmdir` bench.

### JD7 — shaping the tree: panel `mkdir` / `rmdir` (✅ METAL-CONFIRMED 2026-07-12)

JD4 made the tree *navigable*, JD5/JD6 made it *writable*; JD7 lets you *shape* it — `mkdir DOCS/DRAFTS`,
`rmdir DOCS/OLD` from the panel. Together they close the loop: a directory tree you can organize end to
end from the console. JD7 is **thin panel glue** — it adds NO `fat.rs` logic. The directory-mutation
seam already landed as the pi4-lane FATDIRS arc (§FATDIRS above); JD7 *consumes* it call-never-edit,
exactly as JD6's write path rides `create_in_dir`. The whole arc is `shell.rs`-only (two new command
handlers `fs_mkdir`/`fs_rmdir`, the `mkdir`/`rmdir` dispatch arms with DOS `md`/`rd` aliases, and the
help/scope-comment refresh).

**`mkdir` — walk, de-dup, create.** `fs_mkdir` reuses JD6's `resolve_write_target` to get
`(parent_first_cluster, leaf, parent_canon)`, then — because `fat::create_dir` inherits `create_in_dir`'s
**no-de-dup** contract — `locate_in_dir`s the leaf FIRST: a name already taken (file *or* directory) is an
honest `-EEXIST`, never a duplicate slot. Absent ⇒ `fat::create_dir(parent, leaf)` allocates + `.`/`..`-
initializes the child cluster and links the parent DIR entry; success echoes `created directory
/DOCS/DRAFTS` (the canonical on-disk spelling).

**`rmdir` — walk, pre-check, remove-if-empty.** `fs_rmdir` refuses the root LOCALLY first (`-EBUSY` — the
volume root is unnameable and cluster 0 is not freeable; this also catches `rmdir .` at root and `rmdir ..`
that pops to it), then walks to the parent and `locate_in_dir`s the target. A FILE target is rejected with
`-ENOTDIR` from the shell's own pre-check (so the seam's `Unsupported`-for-non-dir never has to surface);
otherwise `fat::remove_dir(parent, leaf)` verifies emptiness (only `.`/`..`) and frees the one cluster. The
seam maps a NON-EMPTY directory to `IsDirectory`, which the shell renders as `-ENOTEMPTY`. `rm` stays
file-only (a directory is still `-EISDIR`).

**Errno fidelity is shell-side** (the FATDIRS seam reuses existing `FatError` variants — a new variant
would break `shell.rs`'s exhaustive `fat_errno` match, kernel-core). The shell resolves file-vs-dir-vs-root
from the parent walk BEFORE calling, so it emits the POSIX-shaped tags itself:

| condition | who decides | tag |
|---|---|---|
| name already taken | shell `locate_in_dir` before `create_dir` | `-EEXIST` |
| parent missing | `resolve_write_target` (`resolve_path`) | `-ENOENT` |
| parent is a plain file | `resolve_write_target` | `-ENOTDIR` |
| volume / parent-dir full | `create_dir` → `NoSpace` | `-ENOSPC` |
| non-8.3 name | `create_dir` → `Unsupported` | `-EINVAL` |
| `rmdir` a FILE | shell `is_dir` pre-check | `-ENOTDIR` |
| `rmdir` a NON-EMPTY dir | `remove_dir` → `IsDirectory` | `-ENOTEMPTY` |
| `rmdir` the root | shell path pre-check | `-EBUSY` |
| absent name | shell `locate_in_dir` → `NotFound` | `-ENOENT` |

**Principal — unchanged.** The shell is still EL1 ASID 0, the PUBLIC principal; directories don't change
that. The FATDIRS block's locking is sound for these EL1 callers *without* the syscall `NAMESPACE` lock
(they reach `fat.rs` directly). JD7 adds one caller-side note to the ledger: now that the EL1 panel can
`create_dir` (via `mkdir`) as well as remove, the honest residual is symmetric — an EL1-panel-vs-EL0
create/create into the SAME directory is the same EXCLUDED_BY_SEQUENCING class as FATDIRS's ledgered
`remove_dir` TOCTOU (no concurrent EL1 FS mutators run today; the fix is the same future `fat.rs` namespace
lock). Recorded in [`SECURITY.md`](../../SECURITY.md).

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches; `./arroyo test-arm 22`
→ `MISSION SUCCESS`; `UNAOS_GICV3=1 ./arroyo test-arm 40` → CAPSTONE 6/6; `UNAOS_HUBSTORAGE=1 ./arroyo test
25` → `MISSION SUCCESS` (shared `shell.rs` guard); `esp-jetson kernel.elf` links, **108 `tegra:` strings**
(unchanged — the `mkdir`/`rmdir` strings carry no `tegra:` token; validate media by count, not size). As in
JD2–JD6, the SHELL command path is not headless-reachable in-lane (the shell dispatches only on a keystroke,
and tegra never runs in QEMU), so the shell-level verdict is **attended-pending**; the directory PRIMITIVES
that `fs_mkdir`/`fs_rmdir` call — the FATDIRS `create_dir`/`remove_dir` — are already exercised headless by
their own `fatdirs_check` selftest.

**Metal verdict — ✅ METAL-CONFIRMED (2026-07-12 attended bench; Peter at the Orin; serial
`~/unaos-bench/jetson-serial-2026-07-12-180110.log`).** The directory tree created on the panel
(`/DOCS/DRAFTS` + `NOTE.TXT`) SURVIVED a power cycle — `cd` back in and `cat` returned the content
byte-intact; an empty `rmdir` freed its cluster; the `-ENOTEMPTY` (non-empty) and `-EBUSY` (root) probes
tagged honestly; zero BOT-timeout/fault/heal on serial. This also flips **FATDIRS**'s `create_dir`/`remove_dir`
first-silicon verdict — they ran end-to-end on real hardware here for the first time. The money-shot is the bench card
[`jd7-bench.md`](../../../../unaos/scripts/jd7-bench.md): `mkdir DOCS/DRAFTS`, `cd`, `write NOTE.TXT …`,
power-cycle, `cd DOCS/DRAFTS`, `cat` (the created tree survives), then `rm NOTE.TXT`, `cd ..`, `rmdir DRAFTS`.
⚠ Verify the serial bridge captures a full boot BEFORE burning bench time — the round-6 host capture failed
mid-bench (see §JB1f). Repeated `mkdir`/`rmdir` runs accumulate `0xE5` tombstone slots in the parent across
boots (FATDIRS cleanup leaves them; harmless — don't misread as corruption; a card re-prep clears them).

### JD8 — copying files: panel `cp` (✅ METAL-CONFIRMED 2026-07-12)

JD4 navigates, JD5/JD6 write, JD7 shapes; JD8 lets you *duplicate* — `cp README.TXT DOCS/`,
`cp DOCS/A.TXT B.TXT` from the panel. Together they close the file-manager verb set: create, edit,
delete, organize, and now **copy**. (`mv` — the last verb — waits on a future pi4-lane FATMOVE seam
[an "unlink-entry-keep-chain" `fat.rs` op with no existing public twin]; the round-9 seat banked it and
picked `cp`, which is fully in-lane.) Like JD7, JD8 is **`shell.rs`-only and adds NO `fat.rs` logic**: it
composes primitives that already exist — the offset-aware read `read_at` and the JD6 create-or-truncate
write path (`create_in_dir` + `write_grow`) — all **call-never-edit**. One new command handler `fs_cp`
plus the `cp`/`copy` dispatch arm.

**Source, destination, and the `cp FILE DIR/` idiom.** `fs_cp` resolves `src` via the read-only
`resolve_path` and requires a FILE — a plain-`cp` directory source is `-EISDIR` (recursive `cp -r` is
JD9, §JD9 below). The destination is decided by resolving `dst`: an existing DIRECTORY (or the root) receives
the copy under the source's canonical leaf name (`cp A.TXT DOCS` → `/DOCS/A.TXT`); anything else — an
existing file or a not-yet-existing name — is the destination file itself, validated through JD6's
`resolve_write_target` (so a missing dst parent is `-ENOENT`, a dst parent that is a plain file is
`-ENOTDIR`). An existing destination file is truncated in place (delete chain + fresh 0-length entry),
exactly the JD6 `write` create-or-truncate prologue. Copying a file onto itself is refused with `-EINVAL`
— canonical paths are unique per file, so a case-insensitive full-path compare is complete (FAT 8.3 names
are case-insensitive, so `cp A.TXT a.txt` in one directory is honestly the same file).

**Size handling — the M2 decision: streaming, no ceiling.** The copy STREAMS the source in fixed 32 KiB
windows: `read_at(src_fc, src_size, off, buf, 32K)` fills a window, `write_grow` appends it at `off` to
the growing destination, and `(first_cluster, size, off)` advance across windows (the fresh entry begins
at cluster 0 / size 0, and `write_grow` allocates + publishes as it grows). A file of ANY size therefore
copies with a bounded (window-sized) heap footprint and **no truncation** — deliberately no size cap,
unlike `cat`'s 8 KiB display bound. `read_at` is existing public `fat.rs` API (the U9/read-path
offset-aware twin of `read_file`), so streaming reached for no new primitive. The trade-off logged for a
JD9 follow-up: the per-window `write_grow` re-walks the destination cluster chain from its head, so a very
large copy is O(windows²) FAT reads — bounded, and every access rides the JD3 wall-clock BOT pump (a
stalled transfer is `-EIO`, never a hang on the timerless EL1 core), but a future single-pass copy
primitive could tighten it. An empty source copies as 0 windows → a fresh 0-length destination.

**Errno fidelity is shell-side** (the JD6/JD7 pattern, reusing `fat_errno` + shell-owned tags): src
missing → `-ENOENT`; src is a directory → `-EISDIR`; dst parent missing → `-ENOENT`; dst parent is a
file → `-ENOTDIR`; the volume or directory full → `-ENOSPC`; a non-8.3 destination name → `-EINVAL`;
copy-onto-self → `-EINVAL`. On success it echoes `copied /DOCS/A.TXT -> /DOCS/B.TXT (N bytes)` in the
canonical on-disk spelling.

**Principal — unchanged.** The shell is still EL1 ASID 0, the PUBLIC principal; `cp` reads a public
source and creates a public destination — no U6 owner ACL is consulted, correct for the trusted local
console (§JD5). JD8 adds no new lock or namespace surface: it composes the same F3-locked
`create_in_dir`/`write_grow`/`delete_located`/`read_at` primitives JD6/JD7 already exercise and ledgered,
so it inherits their locking analysis unchanged.

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches; `./arroyo test-arm 22`
→ `MISSION SUCCESS`; `UNAOS_GICV3=1 ./arroyo test-arm 40` → CAPSTONE 6/6; `UNAOS_HUBSTORAGE=1 ./arroyo test
25` → `MISSION SUCCESS` (shared `shell.rs` guard); `esp-jetson kernel.elf` links, **108 `tegra:` strings**
(unchanged — the `cp` strings carry no `tegra:` token; validate media by count, not size). As in JD2–JD7
the SHELL command path is not headless-reachable in-lane (the shell dispatches only on a keystroke, and
tegra never runs in QEMU), so the shell-level verdict is **attended-pending**; the read/write PRIMITIVES
`fs_cp` calls are already exercised headless by the U9/read-path and the U10/U11 write fixtures.

**Metal verdict — ✅ METAL-CONFIRMED (2026-07-12 attended bench; Peter at the Orin; same serial log as
§JD7).** A file copied on the panel (`README.TXT` → `/COPIES/README.TXT` via the `DIR/` idiom, plus an
explicit-name `/COPIES/BACKUP.TXT`) SURVIVED a power cycle — both copies `cat`'d intact after re-boot with
the source left byte-for-byte untouched; zero BOT-timeout/fault on serial. The money-shot is the bench card
[`jd8-bench.md`](../../../../unaos/scripts/jd8-bench.md): `cp` a file into a subdirectory, `cat` the copy,
power-cycle, `cat` the copy again (it survives) with the source left untouched, then the error probes
(dir source, self-copy, missing parent, file-parent). ⚠ Verify the serial bridge captures a full boot
BEFORE burning bench time — the round-6/8 host capture failed mid-bench (see §JB1f).

### JD9 — copying trees: panel `cp -r` (✅ METAL-CONFIRMED 2026-07-12)

JD8 duplicates a file; JD9 duplicates a whole subtree — `cp -r DOCS BACKUP` from the panel. It closes the
copy half of the file-manager verb set (navigate, write, shape, copy; only `mv` remains, gated on a future
pi4-lane FATMOVE seam). Like JD7/JD8, JD9 is **`shell.rs`-only and adds NO `fat.rs` logic**: it composes
primitives that all already exist — `read_dir` (JD4) walks the source, the FATDIRS `create_dir` seam (the
JD7 `mkdir` idiom) rebuilds the destination tree, and the JD8 per-file streaming copy (refactored into a
shared `copy_file_into` helper) copies each file — all **call-never-edit**. The `cp`/`copy` dispatch arm
gained a `-r`/`-R` flag; `fs_cp_recursive` is the new handler, `cp_tree` the recursion.

**Source, destination, and the `cp DIR DEST` idiom.** `fs_cp_recursive` resolves `src`:
- a **ROOT** source (`cp -r /`) is refused `-EINVAL` — the volume root has no leaf name to copy *as*, and
  every in-volume destination is a descendant of the root anyway (the self/descendant guard would refuse it);
- a **FILE** source degrades to a plain file copy (`fs_cp`) — POSIX-friendly and honest (`cp -r FILE DST` ==
  `cp FILE DST`);
- a **DIRECTORY** source is the recursive case. The destination follows the same idiom as JD8's file copy:
  if `dst` resolves to an existing **directory** (or the root) the tree lands AS `dst/<src-leaf>`
  (`cp -r DOCS BACKUP` where `BACKUP/` exists → `/BACKUP/DOCS`); a not-yet-existing `dst` **becomes** the new
  tree (`cp -r DOCS NEWNAME` → `/NEWNAME`); an existing **file** at `dst` is `-ENOTDIR`.

**The four guards (M1/M2).**
1. **Self / descendant.** Copying a directory into itself or one of its own descendants is refused `-EINVAL`
   via a case-insensitive canonical-path prefix compare (`is_descendant`: `path` is inside `ancestor` iff it
   is strictly longer, shares the prefix, and the next byte is `/` — so `/DOCSX` is *not* inside `/DOCS`).
   This is what stops an infinite `cp -r DOCS DOCS/SUB` (the destination would be created *inside* the source
   being walked).
2. **Fresh-tree `-EEXIST`.** The top-level target directory must NOT already exist; if it does, refuse
   `-EEXIST`. This is the **simple, safe rule** chosen for the merge-into-vs-refuse decision: `cp -r` always
   creates a brand-new tree, never silently merging into or overwriting an existing one (FAT + our
   truncate-overwrite file copy make a silent merge surprising). A useful consequence: because the top-level
   target is fresh, *every* directory `cp_tree` creates below it sits inside a freshly-created, therefore
   empty, parent — so no child name can ever collide (`create_dir`/`create_in_dir` do not de-dup, but they
   never have to here) and no pre-existing file is ever clobbered. The recursion needs no per-node existence
   check.
3. **Depth bound.** Recursion is capped at `CP_MAX_DEPTH = 32`; exceeding it is an honest `-ELOOP`, never a
   stack blow-out. (`read_dir`'s own chain-loop guard already backstops a malformed self-referential volume;
   the depth cap is the shell-side belt-and-braces.)
4. **Honest partial failure.** A mid-tree error (e.g. `-ENOSPC` part-way through) stops immediately and
   reports the running tally — dirs/files/bytes copied *before* the error — plus the failing path and errno.
   No silent truncation. Nothing is rolled back: the partial tree is left on disk (crash-safe per the
   FATDIRS/JD6 `0xE5`-then-free and child-before-parent ordering), and the operator can `rmdir`/`rm` it. Every
   op rides the JD3 wall-clock BOT pump, so a stalled transfer is `-EIO`, never a hang on the timerless EL1
   core.

`cp_tree` filters the `.`/`..` self/parent links a subdirectory cluster carries (the root has none) at every
level, `create_dir`s each child directory and recurses, and streams each child file through `copy_file_into`
(the JD8 streaming core, now shared by both `fs_cp` and `cp_tree` so the create-or-truncate + windowed
`read_at`→`write_grow` logic lives in exactly one place). On success it echoes
`copied /DOCS/ -> /BACKUP/DOCS/ (N dir(s), M file(s), K bytes)`.

**Errno fidelity is shell-side** (the JD6/JD7/JD8 pattern, reusing `fat_errno` + shell-owned tags): src
missing → `-ENOENT`; ROOT src → `-EINVAL`; dst is a plain file → `-ENOTDIR`; self / descendant → `-EINVAL`;
top-level target already exists → `-EEXIST`; recursion too deep → `-ELOOP`; the volume/dir full mid-tree →
`-ENOSPC` (partial-reported); a non-8.3 child name in the source (should not occur — `read_dir` only surfaces
representable names) → `-EINVAL` from `create_dir`.

**Principal — unchanged.** The shell is still EL1 ASID 0, the PUBLIC principal; `cp -r` reads public sources
and creates public destinations — no U6 owner ACL is consulted, correct for the trusted local console (§JD5).
JD9 adds no new lock or namespace surface: it composes the same F3-locked
`read_dir`/`create_dir`/`create_in_dir`/`write_grow`/`delete_located`/`read_at` primitives JD6/JD7/JD8
already exercise and ledgered, so it inherits their locking analysis unchanged (including the FATDIRS
`create_dir`-into-the-same-directory TOCTOU, EXCLUDED_BY_SEQUENCING today — no concurrent EL1 FS mutators).

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches; `./arroyo test-arm 22`
→ `MISSION SUCCESS`; `UNAOS_GICV3=1 ./arroyo test-arm 40` → CAPSTONE 6/6; `UNAOS_HUBSTORAGE=1 ./arroyo test
25` → `MISSION SUCCESS` (shared `shell.rs` guard); `esp-jetson kernel.elf` links, **108 `tegra:` strings**
(unchanged — the `cp -r` strings carry no `tegra:` token; validate media by count, not size). As in JD2–JD8
the SHELL command path is not headless-reachable in-lane (the shell dispatches only on a keystroke, and tegra
never runs in QEMU), so the shell-level verdict is **attended-pending**; the read/write/dir PRIMITIVES `cp -r`
composes are already exercised headless by the U9 read path, the U10/U11 write fixtures, and FATDIRS's own
`fatdirs_check` selftest.

**Metal verdict — ✅ METAL-CONFIRMED (2026-07-12 attended bench; Peter at the Orin; same serial log as
§JD7).** A directory tree copied recursively on the panel (`SRC` → `DST` and into-dir `SRC` → `/BACKUP/SRC`,
each `(2 dir(s), 2 file(s), 20 bytes)`) SURVIVED a power cycle — the deep file `DST/SUB/B.TXT` `cat`'d
`deep beta` after re-boot, source tree untouched; the guards fired honestly (self-into-descendant `-EINVAL`,
pre-existing target `-EEXIST`, volume-root `-EINVAL`). The money-shot is the bench card
[`jd9-bench.md`](../../../../unaos/scripts/jd9-bench.md): `mkdir` a small source tree with files, `cp -r` it
into a new destination, `ls`/`cat` to verify the tree structure and file contents match, power-cycle, verify
the copy survives, then the guards (self-into-descendant `-EINVAL`, missing source `-ENOENT`, pre-existing
target `-EEXIST`). ⚠ Verify the serial bridge captures a full boot BEFORE burning bench time — the round-6/8
host capture failed mid-bench (see §JB1f). Repeated `cp -r`/`rmdir` cycles accumulate `0xE5` tombstone slots
across boots (the FATDIRS cleanup leaves them; harmless — a card re-prep clears them).

### JD10 — moving & renaming: panel `mv` (✅ METAL-CONFIRMED 2026-07-12)

`mv` is the last classic file-manager verb, and JD10 closes the set: navigate (JD4), write (JD5/JD6),
shape (JD7), copy (JD8/JD9), **move/rename** (JD10). Unlike `cp -r`, a move is **O(1) by reference** — the
file's data never moves; only its directory entry is relinked. JD10 consumes the pi4-lane **FATMOVE** seam
(`rename_entry`/`move_entry`, landed and merged with the FATDIRS/JD7 split) **call-never-edit**: `shell.rs`
is the only file with logic, composing the seam with the JD6 path-resolution idioms
(`resolve_path`/`resolve_write_target`/`normalize_path`) and the JD9 `is_descendant` guard. The
`mv`/`move`/`ren`/`rename` dispatch arm routes to the new `fs_mv` handler.

**Two dispatches, decided by parent.** `fs_mv` resolves `src` to a concrete entry (a ROOT source is refused
`-EBUSY` — the volume root has no leaf to move *as*), takes its parent's first-cluster id via
`resolve_write_target`, and decides the destination with the same `mv SRC DIR/` idiom JD8/JD9 use: an
existing **directory** (or the root) receives the entry under the source's own leaf; anything else names the
destination directly (rename / move-with-new-name). Then it dispatches on whether source and destination
share a parent directory:
- **SAME parent → `rename_entry`** (rewrites the 8.3 name in the existing directory entry in place — a single
  dir-sector RMW). It works on **files AND directories**: an in-place rename leaves `first_cluster` untouched,
  so a renamed directory's own `.`/`..` and its children's `..` links stay correct. **`mv DIR NEWNAME` is
  O(1)** — one entry relink moves the whole subtree, so no `mv -r` is needed (the contrast with `cp -r`).
- **DIFFERENT parents → `move_entry`** (publishes the destination entry over the SAME `first_cluster`, then
  `0xE5`s the source name WITHOUT freeing the chain — the data moves by reference, no copy). **FILES only:**
  a directory across parents would need its `..` rewritten to the new parent (out of the seam's scope), so
  the seam returns `IsDirectory` → the shell surfaces `-EISDIR` with the honest remedy (rename it in place,
  or `cp -r` + `rm -r`).

**The guards (in order).**
1. **Self / descendant.** If the source is a **directory**, moving it onto itself or into its own subtree is
   refused `-EINVAL` via the JD9 `is_descendant` case-insensitive canonical-path prefix compare — the right
   message even though `move_entry` would independently refuse a cross-parent directory move. (`mv DOCS
   DOCS/SUB` is stopped here before any mutation.)
2. **No-clobber `-EEXIST`.** The destination must not already exist. Rather than POSIX's silent overwrite,
   the panel default is no-clobber (`-EEXIST`), mirroring the FATMOVE seam's own dest-exists refusal
   shell-side. The pre-check is **skipped only when the destination IS the source** (same parent + same
   canonical leaf, e.g. `mv FOO.TXT foo.txt`) — a rename to the source's own name, which `rename_entry`
   treats as a no-op success (its documented same-slot contract).

**Errno fidelity is shell-side** (the JD6–JD9 pattern, reusing `fat_errno` + shell-owned tags): src missing
→ `-ENOENT`; ROOT src → `-EBUSY`; dst parent missing → `-ENOENT`; dst parent is a file → `-ENOTDIR`; dst dir
full → `-ENOSPC`; a non-8.3 dst name → `-EINVAL`; a directory across parents → `-EISDIR`. On success the
shell echoes `renamed /OLD.TXT -> /NEW.TXT` (same parent) or `moved /A.TXT -> /DOCS/A.TXT` (across parents),
using the seam's returned canonical destination name.

**Principal + ACL — unchanged, ACL-neutral by construction.** The shell is still EL1 ASID 0, the PUBLIC
principal, and consults no U6/K-line `OWNED_FILES` ACL (§JD5). This matters more for `mv` than for the other
verbs: the pi4 `OWNED_FILES` ACL keys a private file by `(dir_lba, dir_off)`, and `move_entry` writes a NEW
slot — so an *EL0-owned* file moved from a user path would strand its owner row. But a **panel** `mv` runs as
the PUBLIC principal (no ACL row is ever consulted or created), so it is ACL-neutral. The owner-row re-key on
a moved owned file is a future K-line seam, ledgered in the pi4 FATMOVE `SECURITY.md` note; JD10 adds no EL0
ACL plumbing. **Crash safety is the seam's job:** `move_entry` publishes the destination BEFORE `0xE5`ing the
source, so a power-cut mid-move leaves a benign duplicate (two names, one chain), never a lost chain. JD10
adds no new lock or namespace surface — it composes the F3-locked `rename_entry`/`move_entry`/`locate_in_dir`
/`resolve_path` primitives and inherits their locking analysis unchanged.

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches; `./arroyo test-arm 22`
→ `MISSION SUCCESS`; `UNAOS_GICV3=1 ./arroyo test-arm 40` → CAPSTONE 6/6; `UNAOS_HUBSTORAGE=1 ./arroyo test
25` → `MISSION SUCCESS` (shared `shell.rs` guard); `esp-jetson kernel.elf` links, **108 `tegra:` strings**
(unchanged — the `mv` strings carry no `tegra:` token; validate media by count, not size). As in JD2–JD9 the
SHELL command path is not headless-reachable in-lane (the shell dispatches only on a keystroke, and tegra
never runs in QEMU), so the shell-level verdict is **attended-pending**; the FATMOVE primitives `mv` composes
are already gated headless on the pi4 side (`kernel8-test`'s `FATMOVE` witness).

**Metal verdict — ✅ METAL-CONFIRMED (2026-07-12 attended bench; Peter at the Orin; same serial log as
§JD7).** A file moved on the panel (`A.TXT` →rename→ `B.TXT` →move→ `/DOCS/B.TXT`) SURVIVED a power cycle —
`cat /DOCS/B.TXT` returned `hello alpha` intact after re-boot; an in-place **directory rename**
(`mv DOCS NOTES`) carried the whole subtree with one O(1) relink (no copy — `ls NOTES` showed the former
`DOCS` children); the guards fired honestly (dir self-into-descendant `-EINVAL`, cross-parent dir move
`-EISDIR`, missing source `-ENOENT`, no-clobber `-EEXIST`, root `-EBUSY`). **This also flips FATMOVE's own
metal verdict** — its `move_entry` crash-ordering (destination published before the source `0xE5`) ran on
real silicon for the first time, with zero BOT-timeout/fault on serial. The money-shot is the bench card
[`jd10-bench.md`](../../../../unaos/scripts/jd10-bench.md): rename a file in place (`mv A.TXT B.TXT`), move a
file into a directory (`mv B.TXT DOCS/`), power-cycle, and `cat` the moved file to prove it read intact
across the cycle (this also flips FATMOVE's own metal verdict — its `move_entry` crash-ordering runs on
silicon for the first time), then rename a directory in place (`mv DOCS NOTES`, O(1) subtree move) and the
guard/error probes (self-into-descendant `-EINVAL`, cross-parent dir move `-EISDIR`, missing source
`-ENOENT`, pre-existing target `-EEXIST`). ⚠ Verify the serial bridge captures a full boot BEFORE burning
bench time — the round-6/8 host capture failed mid-bench (see §JB1f).

### JD11 — mirroring shell command output to serial (bench-transcript infrastructure)

The round-9 Orin bench (§JB1f heal-tally, 2026-07-12) surfaced a bench-methodology gap: the panel console
has **no scrollback**, and shell command **output** (`ls`/`cat`/`pwd`/verb results) is drawn only to the
panel — only *keystrokes* were echoed to serial (`:: tegra: JD2 — KEY … ::`). So the durable bench record
was keystrokes + driver markers + heal tally, and verbatim command output could not be captured over the
serial bridge or replayed by mbench; card readout was the four-verb bench's bottleneck. JD11 closes the gap
by mirroring command-output lines to serial too, making every future Orin bench self-documenting — a
bench-infrastructure multiplier for the whole metal program, not just the panel.

**Where the output already converges.** Every shell command result reaches the panel through exactly one
sink: `Console::println` (shell.rs calls it for all output — `touch`/`write`/`ls`/`cat`/errno lines/etc.).
JD11 mirrors *there*, so no per-command plumbing is needed and the mirror is complete by construction. A
command that takes the whole screen (`gneiss`/vug) paints the framebuffer directly rather than via
`println`, so it is honestly **not** mirrored — the mirror carries text command output only, not graphics.

**Design — an inert, opt-in output sink (platform-neutral).** `Console` gains an
`out_sink: Option<fn(&str)>` field (`None` on `new()`). `println` pushes the line to the panel history as
before, then — *after* the history push, so a fault in the sink cannot lose the panel line — calls the sink
if one is installed. On every non-tegra surface (x86 GUI, pi `render_service`, headless) the sink is unset,
so `println` is byte-for-byte unchanged and no serial noise appears: **zero off-tegra behavioural change.**
The serial-line FORMAT lives in the tegra caller, not in the shared `console.rs`: the tegra
`jd2_console_pump` calls `console.set_output_sink(jd2_out_sink)` right after building the `Console` (before
the shell-entry banner, so those lines head the transcript), and `jd2_out_sink` — a `cfg(feature = "tegra")`
`fn(&str)` in `main.rs` — emits `:: tegra: JD2 — OUT | <line> ::`. Keeping the `tegra:` marker string in the
tegra-gated caller (not the shared crate) means it compiles into the tegra kernel **alone**; the shared
`console.rs` carries no `tegra:` literal.

**Marker format + why.** The output marker deliberately shares the `:: tegra: JD2 — …` family with the
keystroke marker (`… — KEY …`), so a single `awk '/:: tegra: JD2 —/' <log>` reconstructs the whole
interleaved session — keys typed *and* output produced, in order. `OUT | <line>` carries the verbatim
console line after the pipe. Ordering/locking: `jd2_out_sink` runs synchronously from `println` (called from
`shell::dispatch_command` → `handle_key`), *after* the per-keystroke `KEY` line has already printed and
released the UART; it only touches the serial UART (no re-entrancy into `Console`, no lock the caller holds),
so there is no new lock ordering and no deadlock — output lines simply follow their triggering `KEY` line.

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches; `./arroyo test-arm 22`
→ `MISSION SUCCESS`; `UNAOS_GICV3=1 ./arroyo test-arm 40` → CAPSTONE 6/6; `UNAOS_HUBSTORAGE=1 ./arroyo test
25` → `MISSION SUCCESS` (shared `shell.rs`/`console.rs` guard); `esp-jetson kernel.elf` links
(`540,184 B`), **109 `tegra:` strings** — up 1 from the JD10 baseline of 108. The single new occurrence is
the `:: tegra: JD2 — OUT | {} ::` marker literal (`strings` splits it on the UTF-8 em-dash, so its
`:: tegra: JD2 ` prefix is the counted `tegra:` fragment); the shared `console.rs` adds none. This is the
first `tegra:`-count change since JD2 — validate media by count as before (109 tegra vs virt-clobber ≈ 0/1),
not size. Zero x86 behavioural change (the sink is `None` off-tegra). As in JD2–JD10 the shell command path
is not headless-reachable in-lane (dispatch is keystroke-driven; tegra never runs in QEMU), so the verdict
is **attended-pending**.

**Metal verdict — ✅ METAL-CONFIRMED (2026-07-13 attended bench; Peter at the Orin; serial
`~/unaos-bench/jetson-serial-2026-07-13-133055.log`).** One card session, 4 clean boots / 4 power
cycles, 0 heals / 0 fatals / 0 BOT-timeouts, erratum-1941500 bit8=0 every boot. The whole session
is durable on serial — 397 `JD2 — KEY` + 77 `JD2 — OUT` lines; the round-9 "output vanishes, only
keys echo" gap is CLOSED and every verb is replayable from the capture. (Original expectation kept
below for the record.) The payoff is itself a metal artifact: at the next attended Orin
bench, every `ls`/`cat`/verb result appears on the serial log as `:: tegra: JD2 — OUT | … ::`, so the bench
produces a durable, mbench-able output transcript for the first time (the round-9 bench could not). Bench
card [`jd11-bench.md`](../../../../unaos/scripts/jd11-bench.md): run any output-producing command
(`help`, `ls`, `cat <file>`) and confirm the panel text is reproduced verbatim on the serial capture,
paired with its `KEY` lines. ⚠ Verify the serial bridge captures a full boot BEFORE burning bench time
(§JB1f) — with JD11 the bridge is now the *primary* evidence channel for output, so a mid-bench freeze
costs the transcript.

### JD12 — paging (`head`/`tail`) and wildcard globbing on the panel shell

The classic file-manager verb set closed at JD10 (`mv`) and JD11 made benches self-documenting; JD12 is the
polish pass over that set — two user-facing conveniences, both **`shell.rs`-only and call-never-edit** (they
add NO `fat.rs` logic, riding the existing public read/dir API), so the lane is exactly JD7–JD11's.

**`head <path> [n]` / `tail <path> [n]` — paging (M1).** Print the first / last `n` lines of a file
(default 10). `head` STREAMS from offset 0 through the offset-aware `read_at` in 4 KiB windows and stops the
moment it has seen `n` newlines — so `head 10` of a huge file reads only the first window(s), never the whole
file; a 64 KiB byte ceiling backstops a file with too few newlines so an unterminated giant line still bounds
the read and the heap. `tail` reads a bounded 64 KiB window ending at EOF, renders it, and prints the last
`n` lines; if that window began mid-file it probes the byte just before it to decide precisely whether the
first line is a cut partial (dropped) or a boundary-aligned complete line (kept), and notes the bound. A
directory or the root is `-EISDIR`; an empty file prints nothing. The three viewers `cat`/`head`/`tail` share
one `render_text` (LF splits, CR dropped, other non-printing bytes → `.`), and `cat`'s body was refactored
onto a `cat_render` helper (byte-identical output) that the wildcard `cat` reuses — so a file reads
identically however it is viewed, and mirrors identically into the JD11 serial transcript.

**Wildcard globbing — `*` / `?` (M2–M3).** A single TRAILING glob in a path's LAST component expands against
its parent directory via the read-only `read_dir` (the JD4 case-insensitive 8.3 match, now with `*` = any
run and `?` = one char, via a small iterative star-backtrack matcher — no recursion, no allocation). Matches
are `.`/`..`-filtered and sorted for a deterministic listing / serial transcript. The engine is invoked ONLY
inside the fs-verb arms — the shared arg-split at the top of `dispatch_command` is UNCHANGED, and the NET
command region (`ifconfig`/`ping`/`arp`/`nc`/`curl` — a sockets-arc lane) never sees a glob. A
leaf with no metacharacter, or a glob confined to a non-trailing component, passes through literally
(byte-identical to pre-JD12; a mid-path wildcard resolves to an honest `-ENOENT`). The verbs it lifts:

- `ls *.EXT` lists the matches (one table line each + the file/dir tally); `cat *.EXT` cats each matching
  file in order (reusing `cat_render`; a directory match is the classic `-EISDIR`).
- `rm <path...>` takes multiple targets and expands wildcards (`rm *.TMP`); `cp [-r] <src...> <dst>` and
  `mv <src...> <dst>` take multiple sources with the LAST path the destination — with more than one source
  the destination MUST be an existing directory (`-ENOTDIR` otherwise, since several files can only land
  INTO a directory), and each source rides the existing `fs_cp`/`fs_cp_recursive`/`fs_mv` via the
  `SRC DIR/ → DIR/<leaf>` idiom. The single-source / no-wildcard case is a fast path, byte-identical to
  pre-JD12. Expansion is **SNAPSHOT-then-act**: the match list is captured before any mutation, so a
  `rm *.TXT` / `mv *.LOG ARCHIVE/` that deletes or moves as it goes never invalidates its own list; each
  concrete target is then re-resolved by its per-file helper (stale-proof, the JD4 cwd model). A wildcard
  that matches nothing is an honest per-pattern `no match` note.

**PRINCIPAL / ACL unchanged.** The shell is still EL1 ASID 0 = the PUBLIC principal; paging is read-only and
globbing only multiplies the same per-file operations, so JD12 adds no new `fat.rs` surface, no new lock, and
no new ACL interaction — it is a pure `shell.rs` composition of primitives JD4–JD11 already ledgered.

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches (no new warnings);
`./arroyo test-arm 22` → `MISSION SUCCESS`; `UNAOS_GICV3=1 ./arroyo test-arm 40` → CAPSTONE 6/6;
`UNAOS_HUBSTORAGE=1 ./arroyo test 25` → `MISSION SUCCESS` (the shared `shell.rs` guard); `esp-jetson
kernel.elf` links, **109 `tegra:` strings** — UNCHANGED from JD11 (the new verbs carry no `tegra:` token;
validate media by count, not size — the ELF grew to ~725 KB purely from the base's merged SOCK-3/UNAFS-K3
work, not from JD12). Zero x86 behavioural change (the shell command path is keystroke-driven and not
headless-reachable in-lane; tegra never runs in QEMU). A 1-lens adversarial review (refute-mode) found no
data-correctness bug — `glob_match`'s backtrack, `cat_render`/`ls_resolved` byte-identity, and the
snapshot-then-mutate safety all cleared; two low-severity truncation-note edges it raised were folded in
(`head` notes when lines remain, not merely when it stopped short of EOF; `tail` keeps a boundary-aligned
first line).

**Metal verdict — ✅ METAL-CONFIRMED (2026-07-13 attended bench; same card session + serial log as
the JD11 confirm above).** `head`/`tail`: content-read, `-EISDIR`, `-ENOENT`, no-hang all correct on
silicon. Glob: `ls`/`cat`/`cp`/`mv`/`rm` all expand+sort correctly; the `-ENOTDIR` guard fires on
multi-source→non-dir; a glob-copied `DOCS/A.TXT` and glob-moved `ARCHIVE/C.LOG` survived a REAL
power cycle. Coverage note (not a defect): the panel's write/append verbs insert no newline, so
panel-authored files are single-line and last-N tail truncation was never distinguished from head on
metal — a true `tail N` witness needs a pre-seeded multi-line file (future bench prep item). ⚠ Bench
lesson (hazard, cross-track): macOS AppleDouble `._*` sidecars are glob-visible on FAT via 8.3 short
names (`_~8.TXT` matches `*.TXT`) — `dot_clean` the DATA card too, not just the boot stick.
(Original expectation kept below for the record.) As in JD2–JD11 the interactive path can only be exercised on
silicon. Bench card [`jd12-bench.md`](../../../../unaos/scripts/jd12-bench.md): page a file with
`head`/`tail`, then glob `ls *.TXT` / `cat *.TXT` / `cp *.TXT DOCS/` / `rm *.TMP` / `mv *.LOG ARCHIVE/`, and
confirm on the JD11 serial transcript that the right files are paged / listed / copied / removed / moved,
that a no-match pattern reports honestly, and that a multi-source copy onto a non-directory is `-ENOTDIR`.
This bench needs a card with several 8.3-named files sharing an extension (create them on the panel first).

### JD13 — recursive delete: panel `rm -r <dir>`

The classic file-manager verb set closed at JD10 (`mv`) with a create/copy/move quadrant, but `rm` stayed
file-only — a directory was `-EISDIR` (use `rmdir`), and `rmdir` removes only an EMPTY directory. JD13 closes
the **destructive** side: `rm -r DOCS` deletes a whole subtree in one command, and it multiplies with the JD12
glob (`rm -r OLD*/`). Like JD7–JD12 it is **`shell.rs`-only and adds NO `fat.rs` logic** — it composes
primitives that all already exist: `read_dir` (JD4) walks each directory, the `fs_rm` file-delete pair
(`locate_in_dir` + `delete_located`, JD6) unlinks each file, and the `rmdir` primitive (`remove_dir`, FATDIRS)
removes each emptied directory — all **call-never-edit**. The `rm`/`del` dispatch arm gained a `-r`/`-R` flag;
`fs_rm_recursive` is the new handler, `rm_tree` the recursion. It is the delete twin of JD9's `cp -r`, inverted:
where `cp_tree` creates top-down, `rm_tree` deletes bottom-up (a directory is emptied before it is removed).

**`-r` is required — the no-`-r` default is unchanged.** Without `-r`, `rm DIR` is still `-EISDIR` (the JD6
behaviour, byte-identical); a recursive delete is a footgun, so it must be asked for explicitly. Flags (leading
`-`) are filtered out of the path list exactly as `cp`/`mv` already do, so `-r`/`-R` may appear anywhere among
the args; a file literally named `-FOO` is reachable as `./-FOO` (the established convention).

**Source, and the two degrade/refuse cases.** `fs_rm_recursive` refuses the **ROOT** first, LOCALLY, before
any walk (`-EBUSY` — a recursive delete of the whole volume is a footgun, and the root is never a removable
directory: cluster 0 is not freeable). This mirrors `fs_rmdir`'s root refusal and also folds `rm -r .` at the
root and `rm -r ..` that pops to it into the same `-EBUSY` (both normalize to `/`). A **FILE** target degrades
to a plain `rm` (`rm -r FILE` == `rm FILE`, POSIX-friendly and honest). A **DIRECTORY** target is the recursive
case: `rm_tree` empties it depth-first, then the now-empty top directory itself is removed via `remove_dir`.

**The recursion (`rm_tree`) — bottom-up, snapshot-safe.** At each level `read_dir` SNAPSHOTS the directory's
entries before any deletion; `.`/`..` are filtered. A child **file** is unlinked by re-locating its slot by
name (`locate_in_dir` → `delete_located`) — run quiet (no per-file console line, so a whole tree yields ONE
summary like `cp -r`, not a flood). A child **directory** is recursed into FIRST (emptied), then `remove_dir`'d
(it now holds only `.`/`..`, so the seam's emptiness check passes). Deleting one entry never invalidates the
walk: a `0xE5` mark on one slot does not move another entry's slot, and each child is addressed by name — so
the SNAPSHOT-then-act property JD12's glob established is carried intact into the recursion (`rm -r *` and
`rm -r OLD*/` never invalidate their own match list). Recursion is depth-capped at `CP_MAX_DEPTH = 32` (the JD9
constant, reused) — an over-deep or malformed self-referential tree is an honest `-ELOOP`, never a stack
blow-out (`read_dir`'s own chain-loop guard is the first line of defence; the cap is belt-and-braces).

**Honest partial failure.** A mid-tree error (e.g. `-EIO` part-way through, or a `-ENOTEMPTY` if a concurrent
mutator raced a directory non-empty — excluded today, see below) stops immediately and reports the running
tally — dirs/files removed *before* the error — plus the failing path and errno, mirroring `fs_cp_recursive`.
Nothing is rolled back: the partial deletion is left on disk (crash-safe per the U10 `0xE5`-then-free ordering
— a name is unreachable before its chain is freed, so a power-cut mid-delete leaves at worst lost clusters,
never an aliased chain), and the operator can simply re-run `rm -r` to clear the remainder. Every op rides the
JD3 wall-clock BOT pump, so a stalled transfer is `-EIO`, never a hang on the timerless EL1 core. On success it
echoes `removed /DOCS/ (N dir(s), M file(s))` — the tally counts the top directory itself (as `cp -r` counts
its top dir).

**Note — no `is_descendant` guard.** `cp -r`/`mv` use the JD9 `is_descendant` prefix compare to refuse copying/
moving a directory into its own subtree (which would otherwise recurse forever, since the destination is created
*inside* the source being walked). `rm -r` has no destination and creates nothing, so that hazard does not
exist — termination is bounded by the finite snapshot at each level plus `CP_MAX_DEPTH`. Consistent with
`rmdir`, `rm -r` also does NOT special-case the current working directory: `rm -r` of the cwd (or an ancestor of
it) succeeds and leaves the JD4 cwd stale, and the very next cwd-relative command re-resolves it to an honest
`-ENOENT` — the documented JD4 stale-cwd model, not corruption.

**Errno fidelity is shell-side** (the JD6–JD12 pattern, reusing `fat_errno` + shell-owned tags):

| condition | who decides | tag |
|---|---|---|
| `rm -r /` (or `rm -r .`/`..` at the root) | shell path pre-check | `-EBUSY` |
| source missing | `resolve_path` | `-ENOENT` |
| `rm DIR` without `-r` | `fs_rm` (`is_dir`) | `-EISDIR` |
| a mid-tree read/free failure | `read_dir`/`delete_located`/`remove_dir` | `-EIO` (partial-reported) |
| recursion too deep / malformed | shell `CP_MAX_DEPTH` cap | `-ELOOP` (partial-reported) |

**Principal — unchanged.** The shell is still EL1 ASID 0, the PUBLIC principal; `rm -r` deletes public
entries and consults no U6/K-line `OWNED_FILES` ACL — correct for the trusted local console (§JD5). JD13 adds
no new lock or namespace surface: it composes the same F3-locked
`read_dir`/`locate_in_dir`/`delete_located`/`remove_dir` primitives JD6/JD7/JD9 already exercise and ledger,
so it inherits their locking analysis unchanged (including the FATDIRS
`remove_dir`-in-the-same-directory TOCTOU, EXCLUDED_BY_SEQUENCING today — no concurrent EL1 FS mutators run).

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches (no new warnings — only
the pre-existing `shutdown` double-`hlt_loop`); `./arroyo test-arm 22` → `MISSION SUCCESS`; `UNAOS_GICV3=1
./arroyo test-arm 40` → CAPSTONE 6/6; `UNAOS_HUBSTORAGE=1 ./arroyo test 25` → `MISSION SUCCESS` (the shared
`shell.rs` guard); `esp-jetson kernel.elf` links, **109 `tegra:` strings** — UNCHANGED from JD11/JD12 (the
`rm -r` strings carry no `tegra:` token; validate media by count, not size). Zero x86 behavioural change. As in
JD2–JD12 the SHELL command path is not headless-reachable in-lane (the shell dispatches only on a keystroke,
and tegra never runs in QEMU), so the shell-level verdict is **attended-pending**; the delete PRIMITIVES
`rm -r` composes are already exercised headless by the U10/U11 write/delete fixtures and FATDIRS's own
`fatdirs_check` selftest.

**Metal verdict — ✅ METAL-CONFIRMED (2026-07-14 attended Orin bench, one card session with JD14; kernel =
`hw-jetson` tip `57ae4b2`, 109 `tegra:` strings; serial `~/unaos-bench/jetson-serial-2026-07-14-101517.log`,
1059 KEY / 149 OUT lines, 5 clean boots, 0 heals / 0 fatals / 0 BOT-timeouts, erratum-1941500 bit8=0 +
CAPSTONE all-6 every boot).** All bench-card sections passed: the tree built, `rm -r` removed it with an
honest summary; every guard fired (`rm DIR` no-`-r` → `-EISDIR`, `rm -r /` → `-EBUSY`, `rm -r NOSUCH` →
`-ENOENT`, `rm -r FILE` → plain delete); the glob form removed several trees; and the power-cycle capstone
held — a re-created same-named tree read back fresh content (`cat` returned the new bytes, not the deleted
tree's), proving the freed clusters were genuinely released and reused across a real power cut.

### JD14 — the `-f`/force + `-n`/no-clobber flag family for `cp`/`mv`/`rm`

The verb set closed at JD13; JD14 adds the POSIX-style flag family that completes the everyday ergonomics —
`cp -f`/`mv -f` to overwrite, `rm -f`/`rm -rf` to delete quietly, `-n` to make the no-clobber default
explicit. Like JD6–JD13 it is **`shell.rs`-only and adds NO `fat.rs` logic** — it composes the existing
public primitives (`locate_in_dir`/`delete_located`/`rename_entry`/`move_entry`, all call-never-edit). A new
`split_flags(argv)` helper parses **bundled short flags** (`-rf` == `-r -f`), which also fixes a latent
pre-JD14 gap: the old exact-token match (`*a == "-r"`) never recognized `rm -rf DIR`, so `rm -rf` silently
fell through to `-EISDIR`.

**No-clobber is now the panel DEFAULT for `cp` AND `mv`.** `mv` already refused a pre-existing destination
(`-EEXIST`); JD14 brings `cp` into line — an existing destination FILE is `-EEXIST` unless `-f`. This is a
deliberate divergence from POSIX `cp` (which overwrites silently): the panel favours safety and cp/mv
symmetry over strict POSIX. It is a behaviour change to plain `cp` onto an existing file (previously a silent
truncate-in-place overwrite, now `-EEXIST`) — no automated gate exercises the panel `cp` path (the shell is
keystroke-driven and tegra-only), so the change is gate-neutral and surfaces only at the attended bench.

**`-f`/force — opt into overwrite:**
- `cp -f SRC DST` overwrites an existing destination FILE via the JD8 truncate-in-place path
  (`copy_file_into` gains a `force` param; the `cp -r` recursion always writes into a freshly-created,
  empty tree, so it passes `force = true` and the guard never trips there).
- `mv -f SRC DST` overwrites an existing destination FILE by **delete-dst-first**: the existing file is
  removed (`delete_located`), then the entry is relinked (`rename_entry`/`move_entry`) into the freed slot.
- A **DIRECTORY** destination is never clobbered even with `-f` (overwriting a whole subtree would need a
  recursive delete) — `mv -f` onto a directory is refused `-EISDIR` ("remove it first (rm -r)"), and
  `cp -r`'s fresh-tree `-EEXIST` rule stands regardless of `-f` (a directory-tree merge/replace is out of
  scope — remove the target with `rm -r` first). This keeps `-f`'s destructive surface bounded to a single
  file, never a subtree.

**`-n`/no-clobber — reassert the default.** `-n` makes the (now default) no-clobber behaviour explicit and,
for safety, **overrides `-f`** if both are given (`force = has(-f) && !has(-n)`).

**`rm -f` / `rm -rf` — quiet on a missing target.** POSIX `rm -f NOSUCH` exits quietly; JD14 suppresses the
`-ENOENT` (a missing leaf, a missing parent component, and a no-match wildcard all go quiet under `-f`), so
`rm -rf OLD*` is the natural idiom that pairs with JD13's recursive delete. Two guards are NOT relaxed by
`-f`: `rm -rf /` is still refused `-EBUSY` (the whole-volume footgun), and a wrong-usage `-EISDIR` (a
directory without `-r`) is still reported — `-f` suppresses only the *missing-target* error, exactly as
POSIX `rm -f` still complains about a directory.

**Flag filtering.** Flags (a `-` followed by one or more ASCII letters) are filtered out of the positional
paths for all three verbs (`mv` gains this; `cp`/`rm` already did). A file literally named `-x` is still
reachable as `./-x` (its letters parse as unknown/ignored flags — the established convention); an arg with a
non-letter after the dash (`-2`) or `-` alone is treated as a path.

**Errno additions** (shell-side, the JD6–JD13 pattern):

| condition | tag |
|---|---|
| `cp`/`mv` onto an existing FILE without `-f` | `-EEXIST` |
| `mv -f` onto an existing DIRECTORY | `-EISDIR` (remove it first with `rm -r`) |
| `cp -r` onto an existing directory tree (even with `-f`) | `-EEXIST` (remove it first with `rm -r`) |
| `rm -f`/`rm -rf` on a missing target or no-match wildcard | (quiet — no output) |
| `rm -rf /` | `-EBUSY` (unchanged — not relaxed by `-f`) |

**Principal — unchanged.** The shell is still EL1 ASID 0, the PUBLIC principal; the flags add no new fat.rs
surface, no new lock, and no ACL interaction — they only gate which existing primitive runs.

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches (no new warnings — only
the pre-existing `shutdown` double-`hlt_loop`); `./arroyo test-arm 22` → `MISSION SUCCESS`; `UNAOS_GICV3=1
./arroyo test-arm 40` → CAPSTONE 6/6; `UNAOS_HUBSTORAGE=1 ./arroyo test 25` → `MISSION SUCCESS`;
`esp-jetson kernel.elf` links, **109 `tegra:` strings** — UNCHANGED from JD11–JD13 (the flag strings carry
no `tegra:` token; validate media by count, not size). Zero x86 behavioural change. As in JD2–JD13 the shell
command path is not headless-reachable in-lane, so the shell-level verdict is **attended-pending**.

**Metal verdict — ✅ METAL-CONFIRMED (2026-07-14 attended Orin bench, same card session as JD13; evidence
line above in §JD13).** All bench-card sections passed: no-clobber default (`cp`/`mv` onto an existing file
`-EEXIST`), `-f` overwrite for both, `mv -f` onto a directory refused, `rm -f NOSUCH`/`rm -rf NOSUCH*` quiet,
bundled `rm -rf DIR` removed a tree, `rm -rf /` stayed `-EBUSY`, and a forced `cp -f` overwrite survived a
real power-cycle (boot-2 `cat` read the overwritten bytes). Two bench findings folded: (1) `cp -r`'s
fresh-tree `-EEXIST` fires on the COMPUTED target (`cp -r SRC EXISTING_DIR` correctly takes the JD9
copy-INTO idiom; the refusal needs `EXISTING_DIR/SRC` to pre-exist — confirmed both ways on silicon; the
bench card's original §4 criterion was wrong and is corrected in-repo, `823b5ba`); (2) `mv -f` in the same
directory prints `renamed` not `moved` — correct JD10 wording (same-parent = `rename_entry`).

### JD15 — `-f` tree-replace for `cp -r`/`mv`: forced replace of an existing directory-TREE destination

JD14 bounded `-f` to a single FILE destination: an existing directory tree stayed `-EEXIST` (for `cp -r`) or
`-EISDIR` (for `mv -f` onto a directory), and the operator had to `rm -r` it first. JD15 closes the last gap
in the flag family — **`cp -rf` and `mv -f` now REPLACE an existing directory-tree destination**, so the
forced verbs behave uniformly whether the destination is a file or a whole subtree. Still **`shell.rs`-only,
zero `fat.rs` mutation** (call-never-edit): it composes the JD13 `rm_tree` + `remove_dir` delete primitives
with the existing JD9 copy / JD10 relink paths.

**The mechanism — delete-dst-first, then a fresh copy/move.** A new `force_remove_existing(fs, de, parent,
leaf, canon)` helper removes whatever occupies the destination (a FILE via `locate_in_dir` +
`delete_located`; a DIRECTORY via `rm_tree` to empty it, then `remove_dir`), leaving the destination absent.
The caller then proceeds down its normal fresh-destination path:
- **`cp -rf SRC DST`** — where JD14 returned `-EEXIST` on an existing target, JD15 (under `-f`) calls the
  helper to delete the target first, then builds the FRESH tree exactly as before. Without `-f` the target
  still stays `-EEXIST` (no-clobber remains the panel default).
- **`mv -f SRC DST`** — the JD14 dir-dest refusal (`-EISDIR`) is replaced: under `-f` the existing directory
  destination is tree-deleted, then the entry is relinked (`rename_entry`/`move_entry`) into the freed slot.
  The JD14 file-overwrite path is unchanged.

**⚠ Crash-safe-PARTIAL — honest, bounded, no rollback (the JD13 discipline).** Because the destination is
deleted BEFORE the fresh copy/move, a power cut in the delete→recreate window leaves the destination
**ABSENT** — never a half-overwritten or silently-merged tree. Nothing is rolled back; the operator re-runs
the `cp -rf`/`mv -f` to complete it. This is the deliberate trade `-f` tree-replace makes: it exchanges the
plain `-EEXIST`/`-EISDIR` refusal for a bounded, honest destructive window. no-clobber stays the DEFAULT —
only `-f` opts in; `-n` is unchanged; plain `-f` on a FILE destination is unchanged; a directory destination
WITHOUT `-f` still returns `-EEXIST` (`cp -r`) / lands the source INSIDE it (`mv` copy-into idiom).

**Guards preserved.** The JD9 self/subtree refusal (`-EINVAL`), the `mv` directory-across-parents refusal
(`-EISDIR`, surfaced BEFORE any delete-dst-first so `-f` never destroys a destination for a doomed move),
and the `cp -rf /` / `rm -rf /` volume-root footgun refusals all stand. The volume root is never a
replace target (a computed target is always a leaf under some parent; a defensive `-EBUSY` covers the
unreachable root case).

**Errno additions** (shell-side, the JD6–JD14 pattern):

| condition | tag |
|---|---|
| `cp -r` onto an existing directory tree WITHOUT `-f` | `-EEXIST` (use `cp -rf`, or `rm -r` it first) |
| `cp -rf` onto an existing file OR directory tree | (replaced — delete-dst-first, then fresh copy) |
| `mv -f` onto an existing directory tree | (replaced — delete-dst-first, then relink) |
| power cut mid-replace | destination ABSENT (crash-safe-partial; re-run to complete) |

**Principal — unchanged.** Still EL1 ASID 0, the PUBLIC principal; JD15 adds no new fat.rs surface, no new
lock, and no ACL interaction — it only sequences existing call-never-edit primitives.

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches (no new warnings — only
the pre-existing `shutdown` double-`hlt_loop`); `./arroyo test-arm 22` → `MISSION SUCCESS`; `UNAOS_GICV3=1
./arroyo test-arm 40` → CAPSTONE 6/6; `UNAOS_HUBSTORAGE=1 ./arroyo test 25` → `MISSION SUCCESS`. Zero x86
behavioural change. As in JD2–JD14 the shell command path is not headless-reachable in-lane (keystroke-driven,
tegra-only), so the shell-level verdict rode the bench card — and is now **✅ METAL-CONFIRMED (2026-07-15
attended Orin bench, serial `jetson-serial-2026-07-15-092500.log`)**: default `-EEXIST`, `-rf` differing-tree
replace (delete-then-rebuild, prior nested content gone), `mv -f` file-over-dir, `-EISDIR`-before-delete,
both `-EINVAL` self-guards and the `-EBUSY` root refusal under `-f`, and power-cut durability of a completed
replace. Card §3 errata: `cp -rf NEW OLD/NEW` onto an existing dir follows the copy-INTO idiom (nests) —
consistent with §2/POSIX; the true replace form is `cp -rf NEW OLD`.

### JB1f — the unhealed early-vector window (the round-6 boot crash), closed (`85f74f8`)

**The evidence (2026-07-11 attended bench, real Orin).** Kernel `446abd3` (the JD6 tip): 2/2 boots
FATAL within ms of `panel LIVE`, inside `fbcon::Sink::write_str`'s per-char glyph loop (nm-confirmed).
Boot A: `ESR=0x2000000` (EC=0 UNDEF-class) at a font-table `ldrb`, EC0-probe D-side readback == the
ELF word exactly — the proven I/D divergence. Boot B: `ESR=0x96000004` (data abort) with
`FAR=0xfffffffffffffed0` — x20 (the sink pointer) reloaded as `-0x130`, corrupted silently upstream;
its ELR sits exactly one A78 I-cache line (0x40) past Boot A's. Kernel `7a126f5` (the JD5-metal
lineage): 2/2 boots CLEAN — and boot 2 carried a HEALED phantom strike, proving the erratum active on
the board that day. Both fatal dumps printed SPSR — a format only `mmu_tegra`'s Part-C
`tegra_fault_handler` emits — pinning both crashes inside the **unhealed window**: the stretch between
`mmu_tegra::init` (which installs the divergent probe-and-spin Part-C vectors at the MMU switch) and
`exceptions::install` at JM4, a stretch that mirrors the whole early boot log glyph-by-glyph once
`fbcon::init` brings the panel up — the boot's heaviest ifetch+store workload, with no heal armed.

**Diagnosis (2-lens + adjudicator panel, unanimous).** One silicon defect, two flavors, plus one
kernel-side latent gap. The bullet is the documented **A78AE erratum 1941500** (arch_arm64.md "JB1
result": r0p1 in range, CPUECTLR_EL1[8] ships clear and is EL3-gated): the UNDEF flavor (Boot A) is
exactly what the JB1e heal retries through; the valid-but-wrong-decode flavor (Boot B — the
historically proven victim word `0xa9454ff4` decodes to `ldp x20, x19, [sp,#0x50]`, an epilogue-shaped
stale fetch that loads x20 with stack garbage) corrupts silently and no OS-side heal can catch it.
**The VPERF fbcon rewrite was exonerated hunk-by-hunk**: every new arithmetic site is compile-time
`cfg(target_arch = "x86_64")`, the aarch64-visible edits resolve to `&self.fb` (semantically identical
to the metal-proven lineage), and every reachable span already used the byte-stride with clamp-to-len
— the Orin's padded stride (2048 px vs 1920 width) was a red herring. What the 7a126f5→446abd3 window
DID change is ~2,400 aarch64 text lines of **binary layout** (K1 syscall, shell, fat — not VPERF
semantics), re-rolling which hot PCs sit on vulnerable I-cache lines. **Ledger note (pattern
sensitivity):** erratum-1941500 strikes are deterministic per binary+flow — treat per-binary layout
luck as expected variance; a layout shift can move the strike site into ANY hot loop, which is why the
whole boot must run under healed vectors rather than chasing the loop of the week. No speculative
video-code change was made (M2 = this note).

**The fix (JB1f, `85f74f8`) — three parts:**
1. **Install the healed `exceptions.rs` vectors EARLY**: `tegra_early_stop` now calls
   `exceptions::install()` right after the mmu-regs banner, BEFORE fbcon starts mirroring. Chosen over
   arming a heal inside the Part-C vectors: one heal implementation (metal-proven, full GPR+FP frame,
   per-strike serial line, naturally shared budget) beats duplicating frame/heal asm that `global_asm!`
   macro scoping cannot share. Part C keeps its probe-and-spin role for the (now three-serial-line)
   switch window itself. Audited safe that early: `BOOT_EL` latches 2, serial is live, the fatal path
   busy-spins (`timer::LIVE` false), and the IRQ entries stay dormant — the HCR_EL2 routing bits move
   earlier but DAIF stays fully masked until JM4's `enable_irq`.
2. **Nest-safety** (panel fold-in #1): `__vec_sync` banks ELR/SPSR/SP_EL0 to its frame and restores
   them before the heal `eret` — a sync fault nesting inside the handler re-banks the per-core
   registers and previously retargeted the outer eret (silent PC corruption of exactly the Boot-B
   shape). The EL bank is a **runtime** `CurrentEL` check, not `__vec_irq`'s compile-time suffix:
   on tegra this vector genuinely serves EL2 (pre-drop) and EL1 (post-drop CAPSTONE, where a heal
   has fired on metal), and an `ELR_EL2` access at EL1 itself UNDEFs.
3. **Heal-storm hardening** (fold-in #2): global budget 64 → 1024 (64 was sized to the
   isolated-strike era; a hot-loop site can legitimately re-strike across iterations), plus a
   consecutive-same-PC cap (32) preserving the wedged-core stop — a different healed PC proves
   progress and resets the streak. The counter is `fetch_add` (the old load-then-store pair was
   non-atomic); same-PC repeats print every 8th line (~8 ms of 115200-baud UART per line at loop
   frequency); the fatal path and `install()` print the heal tally when nonzero, so a
   `try_lock`-skipped heal line can never masquerade as a clean boot.

**Gate:** QEMU byte-equivalent everywhere (the heal never fires in QEMU): `check` +
`UNAOS_TEGRA=1 check` both arches; `test-arm 22` MISSION; `UNAOS_GICV3=1 test-arm 40` CAPSTONE 6/6;
`kernel8` + `kernel8-test` 23 PASS 0 FAIL + CAPSTONE 6/6 + K1 witnesses; `esp-jetson` links,
108 `tegra:` strings. Zero x86 delta. **Metal expectation:** survives `panel LIVE` ×3 boots minimum;
a phantom strike prints a heal line (or a later tally) and CONTINUES; then the JD6 bench card runs to
completion on the same kernel. A silent hang is a FAIL — screen state + serial silence together decide.

> **✅ JB1f METAL VERDICT (attended bench, 2026-07-11 — PASS, panel-observed).** The JB1f kernel
> (`e074518` tip, sha-verified media) ran the full bench on the crash-day board: boots survived
> `panel LIVE` and ran through the boot mirror — the exact stretch that killed `446abd3` 2/2 that
> morning — to the interactive shell, and the JD6 bench card completed on the same kernel (§JD6
> verdict below). Attending-operator verdict: **pass 100%**. ⚠ Evidence caveat, recorded honestly:
> the HOST-side serial capture failed mid-bench (the dated log froze at boot 1's early-UEFI bytes;
> the bridge stdout caught a later boot's MB2 fragment) — so there is NO replay log for an mbench
> assert and no per-strike heal-line tally; the verdict rests on the attended panel observation,
> which is sufficient for the two criteria that matter (boots visibly completed = not a silent
> hang; the JD6 card visibly completed). Whether any strike was silently healed is unknowable from
> this capture — irrelevant to the survival criterion, but the NEXT bench should fix the bridge
> (probe re-enumeration mid-bench is the suspect) and re-capture a serial-asserted boot for the
> tally record.

> **✅ JB1f HEAL-TALLY CLOSED (round-9 attended bench, 2026-07-12 — the honest gap above is filled).**
> The JD7–JD10 kernel (`a834b8f`, `540,064 B`, 108 `tegra:` strings) ran on the Orin with the serial
> bridge verified capturing a FULL boot from byte 0 BEFORE bench time (STEP-0 discipline — the round-6/8
> fix). Across **4 clean boots / 4 power cycles** (one per JD money-shot), the capture stayed live the whole
> session (`~/unaos-bench/jetson-serial-2026-07-12-180110.log`, 318 KB, 1365 keystrokes echoed): every boot
> reached `panel LIVE` → CAPSTONE 6/6 → the interactive shell, and there were **ZERO heal lines and ZERO
> fatal/panic/BOT-timeout across all four boots** — the tally machinery is silent, which (since the fatal
> path and `install()` print the tally when nonzero) means the boots took **0 erratum-1941500 strikes** in
> the healed window, not that strikes were silently absorbed. `JB1d — CPUECTLR_EL1=…(bit8=0)` read cleanly
> each boot. This is the serial-asserted record the round-6 verdict lacked: the JB1f window is healthy on
> this binary, and per-binary layout luck (a strike site landing in the window) is the documented variance —
> none landed here. The bridge survived every board power-cycle without re-enumerating (no re-run needed).

### JD16 — `ls -l`: long listing with REAL FAT timestamps

JD1–JD15 kept `fat.rs` **call-never-edit** for the shell verbs. JD16 is the first arc to touch it, and the
edit is deliberately narrow: a **read-side-only** addition to the parsed directory entry. The `-f`/`-n` flag
family and the file/dir verbs never needed a timestamp; `ls -l` does, and FAT already carries one in every
short directory entry — JD16 simply surfaces it.

**The `fat.rs` read-side grant (bounded).** `DirEntry` gains two fields, `mtime_time` and `mtime_date`, filled
by `classify_dir_slot` from the standard FAT short-entry offsets **0x16 (last-write time)** and **0x18
(last-write date)** — the same 32-byte slot the existing walkers already parse, so there is **zero extra I/O**
and every pre-JD16 caller is byte-identical (the two new fields are simply ignored by code that does not read
them). Nothing else in `fat.rs` changes: no write primitive, no entry-layout serialization, no lock. This is
strictly the DirEntry struct + parse path, so the concurrent x86 write-side arc (STOR-S8) reconciles cleanly.
Creation time (0x0E/0x10) is intentionally **not** read — mtime is what `ls -l` shows, and a second timestamp
would only widen the reconciliation surface.

**The FAT timestamp format — documented honestly.** FAT packs the moment into two 16-bit words:

| word | offset | bit layout |
|---|---|---|
| DATE | 0x18 | bits 15..9 = `year − 1980`, bits 8..5 = month (1..12), bits 4..0 = day (1..31) |
| TIME | 0x16 | bits 15..11 = hour (0..23), bits 10..5 = minute (0..59), bits 4..0 = **seconds/2** |

Consequences, stated plainly: the **epoch is 1980-01-01**; the resolution is **2 seconds** (the low bit of
real seconds is unrepresentable); and there is **no timezone** — the on-disk value is wall-clock local time as
whatever tool wrote it saw, with no stored UTC offset, so `DirEntry::mtime()` presents the packed fields
verbatim (a new `FatTimestamp { year, month, day, hour, min, sec }`). An **all-zero pair** decodes to the
`is_zero()` sentinel (month/day 0) — a value a real stamp never produces — so the display renders it honestly
rather than as a bogus 1980 date.

**The shell (`shell.rs` FAT-verb region).** The `ls` arm parses an `-l`/`-L` flag (the JD14 convention: a
`-`+letters arg is a flag and is filtered out of the positional path, so a file literally named `-l` is still
reachable as `./-l`; unknown flag letters are ignored). Plain `ls` is **unchanged** — byte-identical short
table. `ls -l` adds the FAT last-write timestamp column between size and name (a directory shows `<DIR>` and a
trailing `/` marker):

```
ls -l
       42  2026-07-14 11:37:22  README.TXT
    <DIR>        2026-07-14 11:38:04  DOCS/
       17         -            K4TEST.TXT
2 file(s), 1 dir(s)
```

`fmt_mtime` renders a zeroed stamp as a dashed placeholder of the same width — the honest display for entries
a host tool wrote with a 0 field, **and for every kernel-written entry** (see below). The long format threads
through the same `print_dir_listing` used by both the single-path `ls` and the JD12 wildcard `ls *.EXT`, so
`ls -l *.TXT` gets the timestamp column too.

**What a KERNEL-written file's timestamp actually contains — observed, not invented.** The kernel has **no
RTC**. The `fat.rs` create path (`create_in_root`/`create_in_dir`) zeroes the entire 32-byte entry except
name/attr/first_cluster/size — so the time and date words are written as **0**, and the JD5/JD6 write/append
paths only republish size + chain-head (a U10 read-modify-write), never the timestamp. Therefore **a file the
OS itself creates or writes carries an all-zero mtime**, which `ls -l` renders as the dashed placeholder. That
is the correct, honest verdict for this arc: the OS does not fabricate a clock reading. Files written on the
host (by `mkfs`/copy tools) carry whatever real timestamp that host stamped, and those show through faithfully.
**A real on-write clock (RTC read on Pi/Jetson, or a monotonic-since-boot stamp) is a named FUTURE arc**, not
JD16 — JD16's contract is to display truthfully whatever the on-disk field holds.

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches (no new warnings beyond
the pre-existing set); `./arroyo test-arm 22` → `MISSION SUCCESS`; `./arroyo kernel8-test` → **40 PASS / 0
FAIL** (this battery protects `fat.rs`, shared with the Pi image); `./arroyo test 25` → `MISSION SUCCESS`
(x86, `fat.rs` shared there too). As in JD2–JD15 the shell command path is not headless-reachable in-lane, so
the shell-level `ls -l` verdict is **✅ METAL-CONFIRMED (2026-07-15 attended Orin bench)**: a host-written
file's stamp showed through to the exact second (09:20:34), every kernel-written entry showed the honest
dash (bench card `unaos/scripts/jd16-bench.md`).

### JD17 — the KERNEL CLOCK: `date -s`-seeded wall time that stamps FAT mtime

§JD16 exposed the honest gap: with no RTC the kernel reads, every kernel-written FAT entry carried an all-zero
mtime and `ls -l` showed a dashed placeholder. JD17 closes that gap **without inventing a clock**: the operator
seeds a wall-clock once per boot, the free-running architectural counter extends it forward, and the FAT
create/write **publication** paths stamp mtime from it — but only when the operator has actually set it. UNSET
stays first-class and honest.

**The clock service (`clock.rs`, new).** A `WallTime { year, month, day, hour, min, sec }` (calendar-validated
to the FAT-representable span **1980..=2107**) plus:
- `set(t)` plants an **anchor**: `base_secs` (whole seconds since the 1980-01-01 epoch) paired with the
  architectural counter reading at the moment of setting, under a small `spin::Mutex`. Re-seeding replaces the
  anchor — the operator's correction wins. Out-of-range input returns `Err(())` (the shell shows a usage line).
- `now()` = `base_secs + (CNTPCT_now − anchor_ticks) / CNTFRQ`, or `None` while never set this boot. The
  counter is the **same JD3 timerless mechanism** (`CNTPCT_EL0`/`CNTFRQ_EL0`, EL-independent, never stops) the
  BOT pump and JD4 screen-on-boot deadline already ride.
- `fat_stamp()` packs `now()` into the two on-disk words `(time @0x16, date @0x18)` — bit-for-bit the inverse
  of §JD16's `DirEntry::mtime()` decode (DATE: `year−1980`/month/day; TIME: hour/min/`sec÷2`) — and returns
  **`(0, 0)` while unset**, byte-identical to the pre-JD17 zeroed field that `ls -l` renders as the dash.

`from_secs` **saturates at end-2107** (the last FAT-representable moment) rather than wrapping or panicking, so
a clock left running for 128 years degrades to a pinned honest maximum. Resolution is **2 seconds** (the FAT
packing truncates the low second bit) and there is **no timezone** — FAT stores local wall time with no offset,
exactly as §JD16 documented on the read side.

**The frozen-x86 note — stated honestly.** No calibrated invariant-frequency counter is plumbed on x86_64 in
this kernel (the TSC frequency is measured nowhere), so `monotonic()` returns `None` there and a set clock is
**frozen at its seeded second** (elapsed = 0). No x86 caller sets the clock today; the `date` / `date -s` verb
merely compile. x86 monotonic calibration is explicitly **out of scope** (a named future arc).

**The shell (`shell.rs`).** Two additive arms: `date` prints the current wall clock or `date: clock not set`
when unset; `date -s YYYY-MM-DD HH:MM[:SS]` (seconds optional, default 0) seeds it. `parse_wallclock` enforces
the strict field shapes (dash/colon-separated decimals) and hands the numbers to `clock::set`, which owns the
range validation. A `CLOCK:` help line was added.

**The FAT write-side (`fat.rs`) — publication paths only, RMW-riding, no new lock.** The stamp lands in the
**existing** `with_dir_lock` sector RMWs — no extra I/O, no second crash window:
- **Both create twins** (`create_in_root`/`create_in_dir` — the VERBATIM-TWINNED slot write, kept in sync)
  stamp the two mtime words in the same slot write. The slot is pre-zeroed, so `(0,0)`-when-unset is
  byte-identical to the pre-JD17 create.
- **`write_grow` step-4 publish** calls a new sibling `write_dir_entry_fields_mtime` — identical to
  `write_dir_entry_fields` (the same `first_cluster`+`size` single-sector RMW) but additionally refreshing the
  mtime words. Crucially, **when the clock is UNSET it leaves the existing on-disk words UNTOUCHED** — a
  host-stamped file rewritten by a clockless kernel **keeps its old stamp** rather than being zeroed (strictly
  less destructive than fabricating or erasing).

**What does NOT refresh mtime this arc — the honest gap.** The stamp lands **only on entry-publication paths**
(the two creates and `write_grow`'s step-4 publish). `fat.write_at` — the strictly-bounded **in-place
overwrite** — stays **completely untouched**: it is guaranteed dir-untouched / never-grows / never-allocs, and
the x86 S8 witness and the S3 write-through path lean on exactly that contract. Consequence, stated plainly: a
**pure in-place overwrite does not refresh mtime this arc**. This is not user-visible from the panel shell —
its `write` verb is truncate-recreate (a create, stamped) and its append is `write_grow` (stamped), so **every
shell mutation still stamps**; the only unstamped path is the EL0 in-place `sys_write` syscall, and refreshing
it would widen the S8 reconciliation surface for no shell-visible gain. `rename_entry`/`move_entry` keep the
plain (non-mtime) sibling on purpose — **a rename/move preserves mtime**, and a fresh directory entry was
already stamped at create.

**The unset-honesty contract, in one line.** The kernel never fabricates a reading: unset ⇒ `now()` is `None`,
`fat_stamp()` is `(0,0)`, creates write zero (the dash), and rewrites preserve whatever the on-disk stamp was.

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches (no new warnings);
`./arroyo test-arm 22` → `MISSION SUCCESS`; `UNAOS_GICV3=1 ./arroyo test-arm 40` → CAPSTONE 6/6;
`./arroyo kernel8-test` → **0 FAIL** (this battery protects `fat.rs`, shared with the Pi image);
`UNAOS_HUBSTORAGE=1 ./arroyo test 25` → `MISSION SUCCESS` (x86, shared shell/fat guard). The wall-clock stamp
is not headless-reachable in-lane, so the shell-level verdict rode the card — now **✅ METAL-CONFIRMED
(2026-07-15 attended Orin bench)**: unset-honest both boots, seed counter-extended across live `date` reads,
out-of-range `date -s` rejected without disturbing the set clock, post-seed files stamped at the FAT
2-second resolution while a pre-seed file kept its dash, the stamp byte-identical across a genuine power
cut, and the next boot up unset again (bench card `unaos/scripts/jd17-bench.md`).

### JD18 — read-only TREE TOOLS: `find` (recursive glob search) + `du` (subtree size tally) + `uptime`

Three read-only panel additions built entirely from primitives the file-manager verb set already ships — **`shell.rs`-only, zero mutation, `fat.rs` call-never-edit, NET arms + unafs verbs untouched.** They compose the JD9 `cp_tree`/JD13 `rm_tree` `read_dir` SNAPSHOT walk, the JD12 `glob_match`, and the JD17 clock's additive `uptime_secs()` helper; `.`/`..` are filtered at every level and recursion is bounded by the shared `CP_MAX_DEPTH` (=32, honest `-ELOOP`). A mid-walk read error stops with an honest `path: reason (-EIO)` and the partial results already printed — nothing is invented.

**`find <root> <pattern>`.** Recursively walks the tree under `<root>` (a directory path; one argument = the pattern with root defaulting to `.`, two = explicit root + pattern) and matches each entry's on-disk 8.3 name against `<pattern>` with the **existing JD12 `glob_match`** (case-insensitive; `*`/`?`; a literal pattern is an exact-name match). Each hit prints as its full canonical path — a directory with a trailing `/` — followed by an honest `N match(es), M dir(s) scanned` tally, where *dirs scanned* counts every `read_dir` level (the root included). A subdirectory is always recursed into whether or not its own name matched. Errors are honest: a missing root is `-ENOENT`; a **FILE root degrades to a single self-match test** (the POSIX shape — `find` on a file tests that file, `0 dir(s) scanned`); a mid-walk I/O error reports the path + errno with the partial hits standing.

**`du <dir>`.** Same read walk. For each **direct child** of `<dir>` it prints the child's total bytes — a file is its own size, a directory is the recursive sum of its subtree — then a `total: N byte(s) in M file(s), K dir(s)` line. **FAT directory ENTRIES themselves report size 0** (the on-disk size field is zero for directories — only file sizes are real bytes), so a directory contributes only the sum of its descendant files. `du FILE` is that file's single line. A missing path is `-ENOENT`; a mid-walk read error reports the path + errno and the `total:` line stays honest for what was scanned before the stop.

**`uptime`.** Seconds since boot from the architectural counter, via a small **additive** `clock::uptime_secs() -> Option<u64>` = `CNTPCT_EL0 / CNTFRQ_EL0` on aarch64 (the counter resets to 0 at boot and never stops — the same JD3 mechanism `now()` extends from), `None` on x86_64 (no calibrated invariant counter is plumbed). The helper reads the same `monotonic()` source `now()` uses but touches **neither the seed anchor nor the `now()`/`fat_stamp()` logic**. The verb renders `up HH:MM:SS`; when the JD17 wall clock has been seeded it appends the current time — `up 00:12:34 (clock: 2026-07-15 14:32:10)`. x86 prints an honest `uptime: no calibrated counter on this arch`.

**Not in scope:** any mutation, `find -exec`/`-type` flags, mid-path globs (the JD12 trailing-leaf rule stands), `du -h` human units, and sorting beyond the natural walk order.

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches (no new warnings); `./arroyo test-arm 22` → `MISSION SUCCESS`; `UNAOS_GICV3=1 ./arroyo test-arm 40` → CAPSTONE 6/6; `./arroyo kernel8-test` → **0 FAIL** (this battery protects `fat.rs`, shared with the Pi image; these verbs add no `fat.rs` surface); `UNAOS_HUBSTORAGE=1 ./arroyo test 25` → `MISSION SUCCESS` (x86, shared shell guard); `UNAOS_TEGRA=1 ./arroyo esp-jetson` links, validate by `tegra:` COUNT (unchanged — these verbs add no `tegra:` token) never size, built LAST after `test-arm`. The tools are exercised interactively, so the shell-level verdict rode the card — now **✅ METAL-CONFIRMED
(2026-07-15 attended Orin bench)**: `find` recursive glob correct at scale (29 matches / 19 dirs scanned on
the full tree, scoped and no-match forms honest), `du` tallied a seeded tree exactly (12 bytes / 3 files /
1 dir), `uptime` counter-derived both without and with the seeded-clock parenthetical (bench card
`unaos/scripts/jd18-bench.md`).

### JD19 — read-only FORENSIC verbs: `stat` (full on-disk detail) + `hexdump` (bounded)

Two read-only inspection verbs that expose the on-disk truth of a FAT entry — **`shell.rs`-only, zero mutation, `fat.rs` call-never-edit, NET arms + unafs verbs untouched.** Both ride primitives the read path already ships (`resolve_path`/`locate_in_dir`/`read_at`) plus, for `stat`'s attr byte, one raw `block::read_block` of the on-disk directory sector — the same raw block path the `read <lba>` verb uses. Neither is glob-wired: a metacharacter in the path resolves literally, an honest `-ENOENT`, exactly as a mid-path glob does today.

**`stat <path>`.** Prints one directory entry's full detail: the canonical absolute path, kind (file/dir), size in bytes, the raw FAT **attr byte** (hex + decoded `RO`/`HIDDEN`/`SYS`/`DIR`/`ARCHIVE` flags, `-` when none set), first cluster (hex; `0x0` honest for a 0-length file), the FAT last-write stamp (a bare `-` when the on-disk pair is zeroed, via the §JD16 `fmt_mtime`/`FatTimestamp::is_zero`), and the **on-disk location** — the directory-entry LBA + 32-byte slot offset. The parsed `DirEntry` keeps only `is_dir` (not the whole attr byte), so `stat` reads the true byte back from slot offset `+11` of the on-disk directory sector returned by `locate_in_dir` (which yields `(DirEntry, dir_lba, dir_off)`). **`stat /` reports the root honestly** — a directory with **no directory entry of its own** (the FAT root has no parent slot), so the `entry:` line says so rather than inventing an LBA. A missing path is `-ENOENT`.

**`hexdump <path> [off] [len]`.** A bounded dump of a file's bytes via the offset-aware `read_at`: default `off=0`, `len=256`, with `len` **hard-capped at 4096**. Rows are the canonical `OFFSET: <16 hex bytes> | <ascii> |` layout, labelled with the **absolute file offset** (starting at `off`, not from 0 like the raw `read`-verb dump) and non-printables rendered as `.`; a short final row is padded so the ASCII gutter stays aligned. When the file holds more bytes past the dumped window — a cap hit, a short `len`, or both — an honest `[... n more byte(s)]` tail note is printed. An `off` at or past EOF is an honest `offset N at/past EOF` note (no rows); a directory target (and the root) is `-EISDIR`. `off`/`len` accept decimal or `0x`-hex.

**Not in scope:** any mutation, glob expansion for these two verbs, raw-LBA dumps (the `read <lba>` verb already covers that), and any FAT-internal walk beyond the public API.

**Gate (QEMU):** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches (no new warnings); `./arroyo test-arm 22` → `MISSION SUCCESS`; `UNAOS_GICV3=1 ./arroyo test-arm 40` → CAPSTONE 6/6; `./arroyo kernel8-test` → **0 FAIL** (protects `fat.rs`, shared with the Pi image; these verbs add no `fat.rs` surface); `UNAOS_HUBSTORAGE=1 ./arroyo test 25` → `MISSION SUCCESS` (x86, shared shell guard); `UNAOS_TEGRA=1 ./arroyo esp-jetson` links, validate by `tegra:` COUNT (unchanged — these verbs add no `tegra:` token) never size, built LAST after `test-arm`. Exercised interactively; the metal verdict is **✅ METAL-CONFIRMED (2026-07-15 attended bench)** — the
forensic view exact on silicon: attr/cluster/entry-LBA+slot surfaced, host mtime to the second, root/
missing/dir/past-EOF all honest (bench card `unaos/scripts/jd19-bench.md`).

### RAST-TEGRA — first 3D pixels on the Orin panel (`UNAOS_RAST=1`, ⏳ METAL-PENDING)

The platform-neutral software rasterizer (RAST-1) wired to the JD1 panel. With the `rast` knob
armed, `tegra_early_stop` runs the spinning flat-shaded z-buffered cube demo through the **inherited
scanout** — no mode-set, no scanout reprogramming — as the last panel content before CAPSTONE. The
call is `rast_demo_maybe()` at the EL1 tail (post-drop, right before `run_capstone_boot_core`):
it builds a `Screen` over `video::WRITER` (seeded by JD1, mapped into both translation tables so the
carveout is reachable at EL1), detaches fbcon's mirror, then calls the shared, arch-neutral
`rast_demo::run()` — **call-never-edit** on the panel surface (the same present path RAST-1 proved on
x86). `crate::arch::ms()` reads `CNTVCT` on the timerless post-drop core (the VUGFIX fallback), so the
honest fps line still ticks. Design + full detail: [rasterizer.md §4](../08_VIDEO/rasterizer.md).

**Byte-identity.** The wire-in adds zero source lines ahead of any panic `Location` literal — the
runner sits at the file tail and is called on the *same source line* as the terminus, with an
`#[inline(always)]` empty knob-off twin (the PI-V3D-1 panic-line constraint). Verified: the tegra
knob-off kernel is byte-identical to base — `.text a2ce1599…`, `.rodata 5d1f7604…`, `.data 4f1fe11e…`,
`.data.rel.ro e17e3b13…`, 0 `rast` symbols.

**Witness.** QEMU never builds `tegra`, so the on-panel cube rides the attended Orin bench; the honest
QEMU proof of the identical arch-neutral render is the aarch64/**virt** path (GICv2 + `ramfb`):
`UNAOS_RAST=1 ./arroyo test-arm` prints `:: RAST: … spinning cube … ::` + the fps line, and the boot
still reaches `MISSION SUCCESS`.

### JD20 — a visible mouse cursor on the panel (ORIN-POINTER, ⏳ METAL-PENDING)

The composite HID device behind the HS hub enumerates a pointer interrupt-IN endpoint
(`>>> POINTER INTERRUPT IN EP FOUND: 0x82 … ABSOLUTE tablet (proto 0) <<<`), and the shared xHCI
driver has always polled its reports into the dedicated `mouse_data_buffer` and pushed
`pal::Event::Mouse` / `MouseAbsolute` onto the PAL queue (built for the x86 midden GUI). On the Orin
nothing consumed them — the JD2 console owns the panel and only drained `Event::Key`. JD20 wires the
tegra-side pump: the `jd2_console_pump` shell loop (`main.rs`) now drains the pointer events alongside
keys and composites the **shared** `pal::cursor` arrow onto the console's `Screen` back buffer via the
R22 save-under machinery — **`pal::cursor` and `Screen`/`framebuffer.rs` are call-never-edit here**.

**Compositing (save-under, trail-free).** An absolute-tablet report scales raw HID `0..=32767` to the
1920×1200 panel in `cursor::set_abs`; a relative report accumulates via `cursor::move_rel`. Each pointer
event runs the shared triad `restore → move/set_abs → draw_over`: `draw_over` stashes the back-buffer
pixels under the sprite's full bbox (through `TargetPal::read_pixel` → `Screen::read_back_pixel`, cached
RAM — the WC scanout stays write-only) and paints the arrow; `restore` repaints the stash before any
move. **A keystroke erases the cursor first** (`restore`) so the console repaint never captures cursor
pixels into the stash, then the arrow is re-composited on top after the drain — so the cursor survives
console scroll/redraw and never corrupts text. The cursor self-gates on `cursor::visible()` (starts
hidden, auto-hides ~1.5 s after the last report and is swept off that frame), so a keyboard-only boot is
behaviourally unchanged — **no knob**.

**Clicks.** Byte 0 of every pointer report is the button bitmask; the xHCI decoder now edge-detects it
against the previous report (`DeviceSlot::mouse_last_buttons`) and pushes `pal::Event::Button(mask)` on a
0→1 down-edge (release/hold stay silent), bringing the xHCI pointer to parity with the EHCI/rMBP path
which already emitted `Button`. The pump logs each press as a `:: tegra: JD20 — pointer BUTTON … ::`
line; no UI action is wired to clicks yet.

**Shared-file flag (rmbp-lane review).** Two shared files changed and were re-gated on x86:
`drivers/xhci/mod.rs` (additive: one `DeviceSlot` field + button edge-detect + `Button` push — this now
fires for an external USB mouse on x86 too, which `vug`/`pulse` already consume to exit) and `main.rs`
(the tegra-only `jd2_console_pump` loop). `pal::cursor`, `Screen`, and `framebuffer.rs` are untouched.

**Witness / gate (QEMU).** `./arroyo check` + `UNAOS_TEGRA=1 ./arroyo check` green both arches;
`UNAOS_GICV3=1 ./arroyo test-arm 30` → CAPSTONE clean, no `FAIL`/`SERROR`/`PANIC`; `./arroyo test 30`
→ x86 `MISSION SUCCESS` (shared xHCI/GUI guard). QEMU-virt has no pointer, so the cursor rides the
attended Orin bench: on silicon, moving the tablet should paint a white drop-shadowed arrow that tracks
the pointer over the shell without smearing text, and a click should print the JD20 BUTTON line — the
first `:: tegra: JD20 — pointer live … ::` line marks the first consumed report. **METAL-PENDING.**

## 4. Jetson Orin Nano headless bring-up (Arc JM2)

The Orin is brought up **headless over serial**. The only console that has ever
worked on the board is a Raspberry Pi Debug Probe on the carrier's TTL header
(pin 3 = RX, pin 4 = TX, 115200 8N1); the USB-C port never enumerated, and the
only display adapter on hand (a passive DP→mini-HDMI) drives nothing (the Orin's
DisplayPort needs a native or active sink). So the boot path must reach a live
serial console with **no framebuffer** — which is what JM2 makes true end to end.

### Boot flow (esp-jetson media)

`UNAOS_TEGRA=1 ./arroyo esp-jetson` builds a single-FAT32 USB stick
(`EFI/BOOT/BOOTAA64.EFI` + `kernel.elf`) that NVIDIA's on-board UEFI (JetPack 6 /
L4T r36) launches from the UEFI Shell (`connect -r`, `map -r`, then
`FSx:\EFI\BOOT\BOOTAA64.EFI`). From power-on:

1. **Bootloader** runs — confirmed on silicon at the JM1 bench (`UnaOS UEFI
   Bootloader Started`). With `UNAOS_BOOTDIAG=1` it first prints the `BOOTDIAG:`
   block (below).
2. **GOP lookup** now boots **headless** instead of returning `UNSUPPORTED` —
   JM1's dead end (`Failed to get GraphicsOutput handle: NOT_FOUND`). See
   "Headless bootloader" below.
3. Kernel load + relocation + `ExitBootServices`, then `_start(boot_info)` at
   whatever EL the firmware hands off (the kernel boot-diag line reports it).
4. **`tegra` kernel MMU + early platform stop** (`crates/kernel/src/main.rs::
   tegra_early_stop` → `arch::aarch64::mmu_tegra`): **JM3.** The UEFI-handoff tables
   map RAM but **not** the Tegra peripheral MMIO (JM2 R4: the kernel faulted on its
   first UARTC read), so the kernel FIRST installs its **own** translation regime via
   `mmu_tegra::init` — a single L1 of 1 GiB blocks mapping RAM Normal-WB (the GiBs
   derived from the firmware memory map, not hardcoded) + the low-1-GiB Tegra device
   window Device-nGnRE, plus a bounded fault vector — programmed for the handoff EL
   (EL2 primary / EL1 fallback, chosen from `CurrentEL`). Only once that switch lands
   (`SCTLR` M|C|I on) can the serial path reach UARTC. The kernel then prints the two
   `:: tegra: mmu … ::` lines, its banner + boot-diag line, `:: tegra: early platform
   stop (gic/timer discovery = JM4) ::`, and a serial-alive heartbeat loop
   (`:: tegra: heartbeat <n> ::`). It still does **not** bring up the GIC or generic
   timer — those walk QEMU-`virt` MMIO bases unmapped on Tegra234 (**JM4's** job).
   With no timer IRQ there is no `WFI`; the plain spin's climbing heartbeat is the
   liveness verdict. (Before JM3 the first `serial_println!` faulted on the UARTC read
   because the handoff tables did not map the Tegra peripherals — the R4 blocker this
   step removes.)

### Headless bootloader (`fb_addr == 0`)

`crates/bootloader/src/main.rs` used to `return Status::UNSUPPORTED` when the
firmware published no `GraphicsOutput` protocol — invisible on a serial-less box,
and the JM1 stop. Both GOP-acquisition `Err` arms now join the existing headless
path: `fb_addr = 0`, `fb_size = 0`, `FrameBufferInfo` zeroed with
`PixelFormat::Unknown`, `mode_action = 4`. The kernel already treats
`framebuffer_addr == 0` as serial-only (fbcon no-ops, the GUI is skipped), so a
GOP-less platform boots to a serial console instead of bouncing back to the
firmware boot picker. `mode_action = 4` reads out as `headless (no GOP protocol)`
in the boot-log mode-action match. This is the **shared** bootloader, so the x86
rMBP boots through it too — but in QEMU (x86 and aarch64 `virt`) a GOP is always
present, so the headless arms are never taken and boot logs stay byte-identical.

### `BOOTDIAG` block (`UNAOS_BOOTDIAG=1`)

An additive, knob-gated diagnostics block (`bootdiag` cargo feature) prints,
before the GOP lookup: firmware vendor + revision + UEFI spec revision; the
**GraphicsOutput handle count** via `locate_handle_buffer` (so a truly headless
SoC reads 0, rather than JM1's ambiguous `get_handle_for_protocol` NOT_FOUND);
**ConOut's device path**; and — the UART truth — the DTB `/chosen` `stdout-path`,
the node it resolves to, `bootargs`, and the `serial*`/`uart*` `/aliases` (whose
node names carry the physical MMIO base). OFF by default ⇒ byte-identical boot
logs. This is what names the Orin's real console UART for JM3. Only the aarch64
bootloader build reads the knob; the x86 bootloader (built by the `builder` crate)
is unaffected.

### UART / GOP truth table

The `tegra` serial driver's assumptions vs. what the real Orin Nano showed. R4
(2026-07-03) established GOP/firmware and the UARTC fault; **JM3 Part D
(2026-07-04) resolved the rest** once the kernel maps device memory. A claim only
where the serial capture shows it.

| Aspect            | Driver assumption (pre-metal)                            | Metal result (R4 2026-07-03 / **JM3 2026-07-04**)   |
|-------------------|----------------------------------------------------------|-----------------------------------------------------|
| GOP               | none published (headless)                                | **CONFIRMED (R4): `GraphicsOutput handles = 0 (NOT_FOUND)`** — genuinely headless |
| Firmware          | —                                                        | **CONFIRMED (R4): EDK II, fw-rev `0x00010000`, UEFI 2.7** |
| DTB config table  | firmware publishes its FDT                               | **CONFIRMED PRESENT (JM3):** with the corrected `EFI_DTB_TABLE_GUID`, `Found DTB at 0x2679df000, size: 997852` (bootloader), and BOOTDIAG read `model='NVIDIA Jetson Orin Nano Engineering Reference Developer Kit Super'`. R4's "no DTB configuration table" was the **wrong-GUID artifact** (now disproven). ⚠ BOOTDIAG's *full* parse of this 997 KB DTB panics inside `fdt-0.1.5` (`node.rs:472`) — a bootdiag-parser robustness bug the GUID fix exposed (see "JM3 result"); the header/model read is fine, and the kernel path (header-only) is unaffected. |
| Console UART base | UARTC `0x0C28_0000`, NS16550, reg-shift 2 (AON/SPE TCU)  | **CONFIRMED (JM3): UARTC `0x0C28_0000`.** Once the kernel maps it Device-nGnRE, the banner + 72 climbing heartbeats print cleanly over the header — the assumed base is the real console. |
| Handoff EL        | EL2 (QEMU `virt` / Pi UEFI)                              | **CONFIRMED (JM3): EL2** (`EL=2`); the EL2 non-VHE (`E2H=0`) MMU path worked, so the assumption held on A78AE silicon. |
| Generic-timer Hz  | unknown on silicon (62.5 MHz QEMU `virt`, 54 MHz Pi 4)  | **CONFIRMED (JM3): 31.25 MHz** (`CNTFRQ=31250000`) — a new fact, distinct from QEMU/Pi (JM4 derives the tick from it). |

### R4 metal result (2026-07-03, operator-attended)

The Orin booted the `UNAOS_BOOTDIAG=1 UNAOS_TEGRA=1 ./arroyo esp-jetson` media
over a Raspberry Pi Debug Probe on the board's TTL header (pin 3 = RX, pin 4 = TX,
115200; the USB-C port does not enumerate a console). Confirmed on silicon, in
order:

- **BOOTDIAG runs on metal:** `firmware vendor='EDK II' fw-revision=0x00010000
  uefi-revision=2.7`; `GraphicsOutput handles = 0 (NOT_FOUND)`; `ConOut has no
  DevicePath (UNSUPPORTED)`. The `no DTB configuration table published by firmware`
  line also printed but is **UNVERIFIED**: that scan used a wrong `EFI_DTB_TABLE_GUID`
  (fixed in JM3 Part 0), so it would report "no DTB table" whether or not the firmware
  actually published one — re-measured with the corrected GUID at the next attended
  boot (JM3 Part D).
- **R3 headless boot works on metal:** `No GraphicsOutput handle (…NOT_FOUND);
  booting headless (serial only)` — the bootloader proceeds PAST the old JM1 GOP
  stop, parses + loads the kernel (53 pages @ `0x25e5b4000`), and enters it.
  **R1–R3 are metal-confirmed.**
- **The kernel faults on its first Tegra UART access.** UEFI's still-resident
  handler catches it:
  ```
  Synchronous Exception at 0x25E5C52FC   (kernel_base 0x25e5b4000 + 0x112fc)
  ASSERT [ArmCpuDxe] …/DefaultExceptionHandler.c(345)  ->  Resetting
  ```
  Disassembly at that offset (in `serial::__print` → `tegra::write_byte`) shows
  the faulting instruction is `ldr w13, [x9]` with `x9 = 0x0C28_0014` — the
  `read_volatile(LSR)` of the THRE-wait, i.e. the **first MMIO read of UARTC**.
  **Root cause: the Tegra UARTC device region is not mapped in the page tables
  UEFI hands off.** The kernel runs on that map until it installs its own MMU
  (which the `tegra` early-stop build never does — it stops before `arch::init`),
  so any Tegra peripheral MMIO faults. This is an MMIO *translation* fault, not a
  wrong-base *silence*: even the correct UART base faults identically until the
  kernel maps device memory. (Full capture: `unaos/target/serial-orin-jm2.log`.)

**JM3 hand-off:** the Orin kernel needs its own MMU bring-up mapping the Tegra
peripherals (UARTC, then GIC/timer) as device memory before touching them — the
EL2 analogue of the Pi bare-metal `boot::mmu_init`. Until then `serial::tegra`
cannot drive UARTC, and the tegra early-stop's banner/heartbeats never reach the
console. This is the first item on the delta list below.

### JM3 result — kernel-owned Tegra MMU (**METAL-CONFIRMED 2026-07-04**)

JM3 builds and installs that regime. New module
`arch/aarch64/mmu_tegra.rs` (`#[cfg(feature = "tegra")]`): a single L1 translation
table (4 KiB granule, T0SZ=25 → 1 GiB blocks) where `L1[0]` is a **Device-nGnRE,
execute-never** block covering the low 1 GiB (UARTC `0x0C28_0000` and the Tegra234
GIC region `0x0F00_0000` for JM4), and every GiB the **firmware memory map** calls
RAM (`Usable`/`Bootloader`) is a **Normal-WB** block (belt-and-braces: the live
code and SP GiBs are marked too, so the first post-switch fetch/stack access cannot
fault). It reads `CurrentEL` and programs the regime for the EL it is actually at —
**EL2 primary** (`MAIR_EL2=0x04FF`, `TCR_EL2=0x8081_3519` non-VHE short format,
`SCTLR_EL2` read-modify-write M|C|I), **EL1 fallback**. The switch is one
cache-off `asm!` block (clean L1 to PoC → MMU off → reprogram MAIR/TCR/TTBR0 →
`tlbi alle2` → MMU+caches on), after which it installs a bounded 16-entry EL2/EL1
fault vector (Part C: prints `:: tegra: FAULT — ESR/FAR/ELR ::` then spins, turning
a dark post-switch hang into a recorded syndrome). `tegra_early_stop` calls this
FIRST, silently, so the first serial byte of the whole kernel is the post-switch
`:: tegra: mmu live (EL…) … ::` line.

**QEMU cannot model the Orin** (`tegra` is off in every QEMU build — it drives the
QEMU-`virt` PL011, not UARTC), so the QEMU gate here is **byte-stability + compile
only**, and the arc verdict is metal (below). Landed evidence:

- `./arroyo check` green both arches; `UNAOS_TEGRA=1 ./arroyo build` green both legs
  (full codegen — lowers all of `mmu_tegra`'s inline/global asm); `./arroyo
  esp-jetson` links `kernel.elf` (the vector tables land 2 KiB-aligned at the
  expected 0x80 entry stride; `tegra_fault_handler` resolves).
- Full QEMU regression battery byte-stable: `test` (x86 U1a/U1b PASS + MISSION
  SUCCESS), `test-arm` GICv2 (**byte-identical** to the pre-JM3 baseline — all JM3
  code is `tegra`-gated), `UNAOS_GICV3=1 test-arm` (JC2 SMP 3/3, modulo the known
  cross-core SGI-coalescing nondeterminism), `kernel8-test` (Pi M6b/M6d PASS + M6e
  verdict + CAPSTONE 6/6).

**★★ METAL-CONFIRMED (Part D, 2026-07-04, operator-attended).** The attended Orin
boot over the RPi Debug Probe is the verdict, and it passed clean — the first UnaOS
kernel to run its own MMU and drive UARTC on Orin silicon. Capture
`unaos/target/serial-orin-jm3.log` (73 heartbeats, **zero faults / panics /
exceptions**), verbatim:

```
[bootloader] ...booting headless (serial only)
[bootloader] Found DTB at 0x2679df000, size: 997852
:: tegra: mmu live (EL2) — RAM Normal-WB + Tegra Device-nGnRE mapped ::
:: tegra: mmu regs — SCTLR 0x30c5183d->0x30c5183d TCR=0x80813519 MAIR=0x4ff TTBR0=0x25e5eb000 RAM-GiB-mask=0x3fc ::
:: UnaOS aarch64 kernel — Jetson Orin Nano (Tegra234), headless serial console ::
:: AARCH64 boot diag: EL=2  CNTFRQ=31250000 Hz  MMU=on  DAIF(DAIF)=0b1111 ::
:: tegra: early platform stop (gic/timer discovery = JM4) ::
:: tegra: heartbeat 0..72 ::
```

Metal facts (feed JM4): **handoff EL = 2** (the EL2 non-VHE `E2H=0` assumption held
on A78AE); **CNTFRQ = 31.25 MHz** (new — ≠ QEMU 62.5 / Pi 54); firmware
**SCTLR_EL2 = `0x30c5183d`** (M|C|I already set, so our RMW was correctly
idempotent — `old == new`); **TTBR0 = `0x25e5eb000`** (our L1, in RAM GiB 9);
**RAM-GiB-mask = `0x3fc` = GiB 2..9** — the firmware-map-derived RAM span matched the
Orin's DRAM (`0x8000_0000..0x2_8000_0000`) exactly; **UARTC `0x0C28_0000` confirmed**
as the console base. The Part-C fault vector stayed inert (no fault). The DTB is
present (`0x2679df000`, 997 KB) — R4's "no DTB table" was the wrong-GUID artifact,
now disproven.

⚠ **Bootdiag caveat (this capture used non-BOOTDIAG media).** The first Part-D
attempt used `UNAOS_BOOTDIAG=1` media; with the corrected GUID, BOOTDIAG now reaches
the real 997 KB Orin DTB and its `fdt-0.1.5` traversal (`find_node("/chosen")` /
`aliases()`) **panics** (`node.rs:472` "bad node") → the bootloader shuts the board
down *before* the kernel loads. This is a latent JM2-bootdiag robustness bug the
GUID fix exposed (JM2 never parsed a real DTB — the wrong GUID always early-returned;
the crate's node *traversal* panics where its *helpers* were already guarded). It is
**outside the JM3 lane** (bootdiag parser / an `fdt` bump) and flagged as a follow-up.
The JM3 kernel never parses the DTB (`tegra_early_stop` diverges before pci/smp_virt),
so the header-only non-BOOTDIAG path boots cleanly and is what produced the capture
above; `serial-orin-jm3-r1-bootdiag-panic.log` holds the panic + the DTB/model proof.

### JM4 result — Orin GIC-600 + generic-timer interrupt (single core; **METAL-CONFIRMED 2026-07-04**)

JM3 left the Orin kernel spinning its heartbeat after the MMU came up. JM4 brings up
the **Tegra234 GIC-600 (GICv3) + the ARM generic timer on the boot core** so a timer
PPI (INTID 30) is delivered, turning the spin-heartbeat into an interrupt-driven one.
**SMP is deferred** (PSCI-on-Tegra, MPIDR affinity widening, per-AP SGI INTIDs) —
boot core only.

The whole interrupt path was already EL2-aware and is **reused unchanged**:
`exceptions::install` (VBAR_EL2 + `HCR_EL2.IMO` routing), `gic::init` (GICv3 detect +
distributor + this-core redistributor + ICC CPU interface + self-SGI smoke),
`timer::init` (CNTP timer, INTID 30, interval from the 31.25 MHz CNTFRQ),
`enable_irq`, `verify_live`. The **only** Orin-specific change was the GIC base
addresses in `gic.rs`: a third build-time base-set (mirroring `serial.rs`) pointing
the `tegra` build at the authoritative Tegra234 GIC-600 addresses from upstream
`tegra234.dtsi` — **GICD `0x0F40_0000`, GICR `0x0F44_0000`** — both inside the
low-1-GiB Device-nGnRE window `mmu_tegra` already maps. The per-core redistributor
stride is derived at runtime from `GICR_TYPER.VLPIS` (bit 1: a 4-frame GIC-600 is
`0x4_0000`, a 2-frame one `0x2_0000`); it is inert for the single-core boot (the boot
core matches the first redistributor frame before any stride advance) but
correct-by-construction for the deferred SMP arc. `tegra_early_stop` then enters an
interrupt-driven idle — `arch::hlt()` (WFI when the timer IRQ is confirmed delivering,
else poll-spin) with a heartbeat driven by `timer::ticks()` advancing, and a
CNTPCT-driven fallback beat that labels the degraded "GIC up, PPI-30 not delivering"
state rather than dark-hanging.

**QEMU cannot model the Orin** (`tegra` is off in every QEMU build — it drives the
QEMU-`virt` PL011/GIC, not the Tegra234 ones), so the QEMU gate is **byte-stability +
compile only**; the arc verdict is metal. Landed evidence: `check` both arches;
`UNAOS_TEGRA=1 build` both legs; `esp-jetson` links. The GIC change is tegra-gated or
virt-token-identical — the QEMU virt-**GICv2** serial log is **byte-identical**
clean-vs-JM4, virt-**GICv3** SMP stays **3/3** online, the Pi `kernel8-test` log is
identical modulo the known cross-core SMP interleave (proven by a same-binary re-run
showing the same interleave), and x86 stays U1a/U1b PASS + MISSION SUCCESS. (The ELF
hash differs only in LLVM `.llvm.<N>` symbol-mangling suffixes, which never reach
serial — so byte-identical *logs*, not byte-identical *binaries*, is the gate.)
Five-lens adversarial review → two issues, both fixed pre-commit (a wrong-bit VLPIS
test — bit 0 PLPIS vs bit 1 VLPIS; a stale JM3 call-site comment).

**★★ METAL-CONFIRMED (Part D, 2026-07-04, operator-attended).** Booted `./arroyo
esp-jetson` (non-BOOTDIAG) media over the RPi Debug Probe; passed clean on the first
boot — the first UnaOS kernel to take a hardware interrupt on Orin silicon. Capture
`unaos/target/serial-orin-jm4.log` (49 heartbeats, **zero faults / panics / degraded
fallback**), verbatim from the JM3 MMU lines onward:

```
:: tegra: mmu live (EL2) — RAM Normal-WB + Tegra Device-nGnRE mapped ::
:: AARCH64 boot diag: EL=2  CNTFRQ=31250000 Hz  MMU=on  DAIF(DAIF)=0b1111 ::
:: AARCH64 GICv3 init (GICD=0xf400000, GICR=0xf440000, 992 INTIDs) ::
:: GIC self-SGI delivered (v3) ::
:: AARCH64 generic timer armed (CNTFRQ=31250000 Hz, 250 Hz tick, INTID 30) ::
:: AARCH64 timer diag: CNTP_CTL=0x5 (ISTATUS=1)  GICD PPI30 pending=true ::
:: AARCH64 timer LIVE: IRQ delivery confirmed; idle = WFI ::
:: tegra: heartbeat 1..49 (ticks=250..12250, live) ::
```

Metal facts: the authoritative **GICD `0x0F40_0000` / GICR `0x0F44_0000`** addresses
are correct on silicon; the distributor reports **992 INTIDs** (`GICD_TYPER`
ITLinesNumber = 30 → (30+1)×32); the **boot-core redistributor walk found its frame**
(no panic — the VLPIS-derived stride was never needed, as expected for single core);
**self-SGI delivers (v3)** through the ICC CPU interface + the vector; the **generic
timer** at INTID 30 asserts (`CNTP_CTL=0x5`, ISTATUS=1) and the GIC latches the PPI
(`PPI30 pending=true`); `verify_live` confirmed **IRQ delivery**, so idle is **WFI**;
and the heartbeat is **timer-driven** — `ticks` climbing exactly 250/beat with
`live`, the whole timer→GIC→CPU-interface→vector→handler→EOI loop closed on Orin.
No degraded fallback path was taken. This is the interrupt-driven heartbeat verdict.

### JM5 result — Orin SMP via PSCI CPU_ON + cross-core SGI (QEMU-green 3/3; **metal ⛔ blocked on Tegra `CPU_ON`**)

JM4 ran the Orin on its boot core alone. JM5 brings the **secondary Cortex-A78AE cores
online via PSCI `CPU_ON`** and proves cross-core SGI in both directions, un-gating the
JC2 `smp_virt.rs` path for the `tegra` build and making its shared code correct on a
**multi-cluster** SoC. The Orin Nano is a 6-core part (BSP + 5 secondaries).

**The multi-cluster generalization (the crux).** Tegra234 encodes the topology as
**Aff2 = cluster (0–2), Aff1 = core-in-cluster (0–3), Aff0 = 0 always** (from upstream
`tegra234.dtsi`: `cpu@0…cpu@300`, `cpu@10000…`, `cpu@20000…`). So MPIDR Aff0 — which the
QEMU-`virt` single-cluster path used as the core id — is **not** a usable identifier on
Orin. JM5 splits the two roles the old path conflated:

* a **linear index** `0..N-1` (BSP = 0, secondaries 1..), dense and board-independent,
  selects a core's stack / per-CPU block / `CORE_READY` slot, and is handed to a woken
  core as the PSCI **context id** (delivered in `x0`); the AP entry stub uses `x0`
  directly instead of reading MPIDR;
* the **MPIDR affinity** (packed `{Aff3,Aff2,Aff1,Aff0}`) is a separate value used only
  as the `CPU_ON` target and the `send_sgi`/`IROUTER` target, so an SGI/SPI reaches the
  right core across clusters. On `virt` the two coincide (affinity = Aff0 = index), so
  the path stays byte-compatible there.

**Metal-truth core discovery.** Rather than parse the firmware DTB for the fused-core set
(the `fdt-0.1.5` parse of the real Orin DTB panics — task cde963a7), JM5 walks the GIC
**redistributor frames** (`gic::enumerate_redistributor_affinities`), reading each
frame's `GICR_TYPER` affinity — the core set and its real cluster affinities read straight
off the silicon, adapting to whatever the board is. This is the **first code to walk a
non-first redistributor frame on Orin**, i.e. the first metal exercise of JM4's
`GICR_TYPER.VLPIS`-derived stride.

**Delta-list items landed** (all in `smp_virt.rs`/`gic.rs`, shared with `virt`):

* **Part A — Tegra GICR + un-gate.** The tegra SMP kick-off runs in `tegra_early_stop`
  after the JM4 GIC/timer bring-up; APs resolve their own redistributor via the JM4
  Tegra234 GICR base + VLPIS stride (`gic::init_secondary_v3` — inherited, not
  re-hardcoded). `MAX_FRAMES = 8` covers the 6 cores.
* **Part B — `HCR_EL2` in `SEC_CTX`.** The capture/replay now carries `HCR_EL2`; a
  PSCI-reset AP forces `E2H`/`TGE` to the BSP's value (E2H=0) **before** replaying
  `TCR`/`TTBR`/`SCTLR_EL2`, so the translation regime is interpreted correctly regardless
  of the AP's UNKNOWN reset `E2H` (QEMU-invisible; JM3 confirmed the BSP is E2H=0).
* **Part C — `CPTR_EL2` + stack in the asm stub.** The `HCR_EL2` and `CPTR_EL2` replays
  and the stack setup are now in the AP entry asm stub, **before any compiler-generated
  code** (structural, not compiler fortune). A `CurrentEL` guard parks a core that comes
  up at an EL other than EL2 (belt-and-braces for a firmware that drops APs to EL1),
  which the BSP then observes as a clean `CORE_READY` timeout rather than a wedge.
* **Part D — affinity widening.** `send_sgi_v3` fills `ICC_SGI1R_EL1` `{Aff3,Aff2,Aff1}` +
  `TargetList = 1<<Aff0` from the target's real MPIDR (was Aff0-only); `enable_spi_v3`
  writes the full affinity into `GICD_IROUTER`. On `virt` both reduce to the pre-JM5 value
  (byte-identical), so one code path serves both boards.
* **Part E — per-AP distinct SGI INTIDs. DEFERRED** (delta-list follow-up). The BSP→AP
  direction is already individually attributable (each AP's own IPI counter); only the
  AP→BSP proof coalesces (one INTID). Deferred to keep the arc to one clean session.

The PSCI conduit is **SMC** (Orin's ATF/BL31 monitor at EL3, as on QEMU's emulated PSCI);
the tegra caller passes `dtb=0`, so `report_conduit` prints the assumed-SMC line without
touching the panicking DTB parse. `percpu::NUM_CPUS` was raised **4→8** (a Peter-approved
one-line lane extension: additive, inert for pi/virt/x86 — only the static block array
grows) to give the 6-core Orin enough per-CPU slots.

**QEMU gate (functional, not byte-identical — the shared SMP-correctness fixes legitimately
change what `virt` runs).** On QEMU-`virt gic-version=3` the enumerated bring-up is
**3/3 secondaries online + cross-core SGI**, verbatim:

```
:: AARCH64 SMP: redistributor walk found 4 core(s); BSP aff=0x00000000, 3 secondary(ies) to start ::
:: AARCH64 SMP: CPU_ON AP 1 (aff=0x00000001) -> SUCCESS (entry=0x…) ::
:: AARCH64 SMP: AP 1 online (aff=0x00000001) ::   (…AP 2, AP 3…)
:: AARCH64 SMP: BSP -> AP 1 SGI OK (count 0 -> 1) ::   (…AP 2, AP 3…)
:: AARCH64 SMP: AP -> BSP SGI OK (3 online APs pinged, 2 delivered; BSP ipi 1 -> 3) ::
:: AARCH64 SMP: 3/3 secondaries online via PSCI CPU_ON on the GICv3 path ::
```

Intended `virt` log deltas vs JC2: the new `redistributor walk …` discovery line, the
`aff=0x…` fields on the CPU_ON/online/warning lines (affinity-format change), and the
BSP→AP proof targeted by affinity. The rest of the battery:

* **virt-GICv2 — behavior-identical** (no SMP at runtime; `is_v3()` false). Not quite
  byte-identical: the GICv2 and GICv3 `virt` runs are the **same binary** (`gic-version` is
  a QEMU runtime flag, not a compile flag), so the shared v3/SMP code the arc necessarily
  changes (`send_sgi_v3`, `enumerate_redistributor_affinities`, …) is compiled into the v2
  binary too, even though v2 never calls it. The **only** diffs vs the pre-JM5 baseline are
  **two layout-dependent values** — the printed kernel-image size (`max_vaddr`, same page
  count) and `VBAR_EL2` — both shifted by that code growth. **No boot-sequence or behavior
  line differs.** (The per-CPU/stack array sizes are `tegra`-gated precisely so the *arrays*
  don't add to this — the residual shift is pure code size.)
* **Pi `kernel8-test` — byte-identical mod interleave.** The pi build compiles *none* of
  the JM5 code (`smp_virt` and every v3 helper are `cfg(not(pi))`; `percpu::NUM_CPUS` stays
  4). The `kernel8.img` is the **same size** as baseline (differing only in LLVM `.llvm.<N>`
  symbol-mangling suffixes, which never reach serial), and the serial log is the **same set
  of lines** as baseline — a **sorted diff is empty**; the raw diff is only the known
  cross-core scheduler interleave. So pi behaviour is provably unchanged.
* **x86** — U1a/U1b/U2 PASS + xHCI MISSION SUCCESS (arch/aarch64 not compiled).

`check` both arches; `UNAOS_TEGRA=1 build` both legs; `esp-jetson` links.

**Metal (Part F): ⛔ BLOCKED — PSCI `CPU_ON` triggers a fatal Tegra RAS fault (2 operator-attended
attempts, 2026-07-04).** QEMU cannot model the Orin, so the metal boot is the verdict — and it is a
**failure isolated to `CPU_ON`**. Both attempts booted clean through JM3/JM4 and *into* JM5, then the
**first** `CPU_ON` (to a real cluster-0 core, aff `0x00000100`) caused a fatal firmware **RAS
Uncorrectable Error** *before it returned* — no AP ever came online, and the BSP itself powered off
(0 post-fault heartbeats). Syndrome (verbatim):

```
:: AARCH64 SMP: enumerated core 0..7 aff = 0x0 / 0x100 / 0x200 / 0x300 / 0x10000 / 0x10100 / 0x10200 / 0x10300 ::
:: AARCH64 SMP: core 1..7 AFFINITY_INFO=1 -> present ::            (all 8 report present/OFF)
:: AARCH64 SMP: walk found 8 core(s); … 7 present -> starting ::
ERROR:  RAS Uncorrectable Error in IOB … SERR = Error response from slave … IERR = CBB Interface Error
ERROR:  RAS Uncorrectable Error in ACI … IERR = FillWrite Error … ADDR = 0x8000000000000b5c
ERROR:  Powering off core
```

**What metal *did* confirm** (bonus): JM3 MMU + JM4 GIC (`992 INTIDs`) + `timer LIVE` re-ran clean;
the **GICR enumeration works on silicon** — the walk crossed non-first frames (the first metal
exercise of JM4's VLPIS stride) and read all 8 frames' affinities: **two full clusters** (cluster0
`0x0/0x100/0x200/0x300`, cluster1 `0x10000…0x10300`); and the **SMC conduit works** — all 8
`AFFINITY_INFO` SMCs returned cleanly (`=1`, OFF). So the split is sharp: everything up to and
including PSCI *queries* works; only PSCI `CPU_ON`'s core-power action faults.

**Diagnosis.** The `CBB Interface Error` / `Error response from slave` on the Tegra Control Backbone
fabric, raised inside BL31 while servicing `CPU_ON`, is a bus error powering/resetting the target
core — not something our code touches directly. The `AFFINITY_INFO` gate (JM5 attempt-2 fix) did not
help because this firmware reports all 8 die slots present. **Ranked hypotheses for a dedicated
follow-up** (NOT for blind on-metal iteration — the STOP tripwire held):
1. Tegra `CPU_ON` needs **MCE / BPMP coordination** (Tegra's Multi-Core-Environment firmware) that a
   generic PSCI call from our minimal EL2 kernel does not provide → BL31's core-power path errors.
2. A **latent/poisoned RAS condition** surfaced by the first SMC→EL3 barrier (the fault lands exactly
   at the first `CPU_ON`; `ADDR` differs run-to-run: `0x…200`, `0x…b5c`).
3. **Entry point high in DRAM** (kernel at `0x25e52c000` ≈ 9.5 GiB) rejected by BL31's reset-vector
   programming — a low-PA trampoline would test this.
4. **Caller-EL** interaction: we run the whole path at NS-EL2; JetPack's OS calls PSCI from EL1/EL2
   with a fuller ATF handshake.

**Landing:** JM5 is **QEMU-green** (the SMP mechanism is correct for a compliant PSCI/GICv3 — proven
3/3 on `virt`) and **metal-blocked on Tegra `CPU_ON`**. This needs a dedicated "Orin PSCI/MCE core
bring-up" investigation (possibly the NVIDIA-collaboration angle), not a JM5 code fix. Captures:
`unaos/target/serial-orin-jm5-FAIL-rasfault.log` (attempt 1) and
`serial-orin-jm5-FAIL2-affinfo-allpresent.log` (attempt 2, with the enumerated affinities +
AFFINITY_INFO results).

### Orin-metal delta list (feeds JM3 + the cable-day graphical arc)

The `virt` GICv3 + PSCI SMP (JC2) is written to be a small delta to Orin silicon,
but the following must change and are **not** covered by QEMU:

* **Kernel MMU that maps the Tegra peripherals (the R4 blocker).** ✅✅ **DONE —
  METAL-CONFIRMED (JM3, 2026-07-04).** `arch/aarch64/mmu_tegra.rs` installs a
  kernel-owned regime (RAM Normal-WB from the firmware map + the Tegra device window
  Device-nGnRE, EL2 primary / EL1 fallback), the EL2 analogue of the Pi bare-metal
  `boot::mmu_init`/`enable_mmu`; wired into `tegra_early_stop` before the banner. On
  real Orin silicon the switch works at **EL2**, the banner + 72 heartbeats print over
  UARTC `0x0C28_0000`, `RAM-GiB-mask=0x3fc` (GiB 2..9) matches the DRAM span, and there
  are **zero faults**. See the "JM3 result" section for the full capture. The corrected
  `EFI_DTB_TABLE_GUID` also confirmed the Orin **does** publish a DTB config table
  (`0x2679df000`, model 'NVIDIA Jetson Orin Nano … Super') — R4's "no DTB table" was the
  wrong-GUID artifact. (Follow-up, out of the JM3 lane: BOOTDIAG's full `fdt` parse of
  the real DTB panics — see the JM3-result caveat.)
* **GICR base *and* frame stride.** ✅✅ **boot core DONE — METAL-CONFIRMED (JM4,
  2026-07-04)** — `gic.rs` selects the Tegra234 GIC-600 bases (GICD `0x0F40_0000`,
  GICR `0x0F44_0000`) for the `tegra` build and derives the redistributor stride from
  `GICR_TYPER.VLPIS` (bit 1); on real Orin the `GICv3 init (GICD=0xf400000,
  GICR=0xf440000, 992 INTIDs)` + `self-SGI delivered` + `timer LIVE` lines confirm the
  boot-core redistributor + CPU interface + timer PPI all work (see "JM4 result").
  **SMP-arc part ✅ QEMU-green; metal pending (JM5):** `smp_virt.rs` no longer hardcodes
  a virt base — its APs resolve their own redistributor through `gic::init_secondary_v3`
  (Tegra234 GICR base + VLPIS stride), the core set is discovered by walking the GICR
  frames (`gic::enumerate_redistributor_affinities` — the first non-first-frame walk, i.e.
  the first exercise of the VLPIS stride), and `send_sgi_v3`/`enable_spi_v3` are widened to
  the target's full MPIDR affinity (`ICC_SGI1R_EL1` `{Aff3,Aff2,Aff1}` + `1<<Aff0`;
  `GICD_IROUTER` full affinity). On QEMU-`virt` this reduces to the pre-JM5 value; on Orin
  it is the load-bearing multi-cluster path (Aff2=cluster, Aff1=core, Aff0=0). See "JM5
  result".
* **PSCI conduit from the real DTB.** ✅ QEMU-green; metal pending (JM5). JC2 confirmed
  QEMU's conduit is **SMC** via `dumpdtb`. On Orin the boot chain is ATF/BL31 + OP-TEE, so
  SMC is near-certain; JM5 uses **SMC** and — because the `fdt-0.1.5` parse of the real
  Orin DTB panics (task cde963a7) — the tegra caller passes `dtb=0`, so `report_conduit`
  prints the assumed-SMC line without parsing. If `CPU_ON` errors on metal, that is a clean
  diagnostic → STOP (do not blind-try `hvc`). A hand-rolled `/psci method` FDT walk (no
  `fdt` crate) remains a future option, out of the critical path.
* **`SEC_CTX` must add `HCR_EL2`.** ✅ QEMU-green; metal pending (JM5). The capture/replay
  now carries `HCR_EL2`; the AP forces `E2H`/`TGE` to the BSP's value **first** (in the
  entry stub) before the `TCR`/`TTBR`/`SCTLR_EL2` replay, so the regime is interpreted
  correctly regardless of the AP's UNKNOWN reset `E2H`. See "JM5 result".
* **`CPTR_EL2` replay + AP pre-MMU stack spill → asm stub.** ✅ QEMU-green; metal pending
  (JM5). The `HCR_EL2`/`CPTR_EL2` replays and the stack setup are now in the AP entry asm
  stub, **before any compiler-generated code** (structural, not compiler fortune). A
  `CurrentEL` guard parks an AP woken at EL≠2 without touching an EL2 register (→ a clean
  BSP-side timeout, not a wedge).
* **Per-AP SGI attribution via distinct INTIDs.** ⏸ **DEFERRED** (JM5 follow-up). The
  cross-core SGI proof stays "at least once" for the AP→BSP direction (GICv3 coalesces one
  INTID); the BSP→AP direction is already per-core attributable (each AP's own IPI counter).
  Deferred to keep JM5 to one clean session; give each AP a distinct SGI INTID in a
  follow-up so AP→BSP delivery is individually attributable too.

### ORIN-SMP — the CORE3-class audit of the PSCI bring-up + the born-fixed re-derive (phase 1)

The Pi CORE3-SMP fix (§CORE3-SMP: an MMU-off stack spill of the secondary core-id reloaded
stale-cacheable after the MMU turns on) flagged three analogous aarch64 files as out of the Pi
lane — `smp_virt.rs`, `boot_virt.rs`, `boot_tegra.rs`. This arc audits all three for the same
mismatched-attributes coherency hazard and fixes the one that carries it, so the Orin PSCI path
is **born fixed** rather than patched after a (currently metal-blocked) bench regression. The
hazard is **QEMU-invisible** (TCG models no caches) and **image-layout-deterministic**, so the
verdict is the disassembly, not the QEMU battery.

**Audit verdict.**

* **`boot_virt.rs` — SOUND (BSP-only drop, no incoming-id spill).** `drop_to_el1(ram_gib_mask)`
  runs on the boot core alone; there is no PSCI-delivered core-id argument to spill. The one
  MPIDR concern — an EL1 `mrs MPIDR_EL1` reading `VMPIDR_EL2` — is handled: the naked
  `drop_el2_to_el1_virt` seeds `VMPIDR_EL2` from the real MPIDR (`mrs x0, mpidr_el1; msr
  vmpidr_el2, x0`) as its first pair, strictly before the `eret`, and `enable_el1_regime`
  contains no MPIDR read. The EL1 MMU is armed dormant at EL2 (`SCTLR_EL1.M=1` before the eret),
  so EL1 never runs MMU-off. Nothing to fix.
* **`boot_tegra.rs` — SOUND (same shape, `l1_pa` signature audited).** `drop_to_el1(l1_pa)` is
  likewise boot-core-only. The differing signature (`l1_pa` = `MmuInfo::ttbr0_el1`) only flows to
  `TTBR0_EL1` inside `enable_el1_regime` — no MPIDR interaction. The VMPIDR seed order is correct:
  `drop_el2_to_el1_tegra` seeds `VMPIDR_EL2`/`VPIDR_EL2` (after `daifset` masking) before the
  `eret`, and neither `enable_el1_regime` nor the mask touch MPIDR. Nothing to fix.
* **`smp_virt.rs` — HAZARD PRESENT (fixed).** `__secondary_rust_virt` receives the PSCI context
  id (the **linear core index** — deliberately not MPIDR Aff0, which is 0 on every Tegra234
  cluster) in x0 with the MMU off, calls `enable_mmu_virt()` (MMU on), then uses the id for
  `percpu::init`, the `CORE_READY` index, and `serial_println!`. Pre-fix codegen (llvm-objdump of
  the retained `virt` build) showed the exact CORE3 forcing shape:
  `5e740: str x0,[sp]` (MMU-off spill of the id) then `5e780: msr SCTLR_EL2,x8` (MMU on) then
  `5e8dc: bl __print` reading `&core = sp+0` by reference then `5e8e0: ldr x0,[sp]` (cacheable
  reload) feeding the `CORE_READY[core]` Release store. Identical to the Pi: `serial_println!`'s
  Display-by-reference makes the MMU-off stack copy load-bearing. The existing
  `clean_invalidate_range(SECONDARY_STACKS)` before `CPU_ON` narrows but does not delete the
  window (it clears BSP-seeded lines once; it does not make the spill/reload structurally MMU-on).

**The fix (`smp_virt.rs`, born on the idiom, with the Orin correction).** The Pi's literal
"re-derive from `MPIDR_EL1 & 0xff`" cannot apply — the linear index is not recoverable from Aff0
on a multi-cluster part. Instead: the BSP publishes the linear-index to packed-affinity table
(`AFF_BY_INDEX` + an `N_CORES_PUB` Release) before the first `CPU_ON`; the secondary ignores the
now-advisory context id and, **after the MMU is on**, reads its live `MPIDR_EL1` affinity
(`gic::this_affinity()`, full packed `{Aff3,Aff2,Aff1,Aff0}` — never a bare Aff0 mask) and matches
it against the table to recover its own index, parking in `wfe` on no match (the graceful
BSP-timeout failure mode). Post-fix codegen confirms the deletion: `5b5e4: msr SCTLR_EL2` (MMU on)
then `5b5f4: mrs MPIDR_EL1` (id derived MMU-on); the only `[sp]` stores of the derived id
(`5b620: str x19,[sp]`) and its reload (`5b79c: ldr x0,[sp]`) are both MMU-on and
cacheable-coherent; the advisory x0 is never spilled, and the only MMU-off stores are the
non-reloaded callee-saved saves (the function is `-> !`, no epilogue). The stale-line window is
structurally deleted, not patched — mirroring §CORE3-SMP with the multi-cluster affinity decode.

**Gate + status.** `./arroyo check` green (both arches, with and without `tegra`); `test-arm`
GICv3 SMP path brings all 3 secondaries online (each re-derives its correct index), BSP/AP SGIs
deliver 3/3, CAPSTONE 6/6; plain `test-arm` (GICv2 single-core) byte-unaffected (smp_virt
runtime-gated on `is_v3`). QEMU proves only non-regression — the hazard is QEMU-invisible. There
is **no metal leg for this arc**: the tegra binary DCEs `smp_virt` (JM5 Orin PSCI is parked on the
external Tegra BL31/MCE `CPU_ON` RAS fault — see "JM5 result"), so the tegra image is byte-unchanged
by this fix, and the disassembly is the proof of record. When the Orin `CPU_ON` firmware wall is
cleared, the bring-up is already born fixed.

### ORIN-SMP-2 — the JM5 `CPU_ON` firmware-wall INVESTIGATION probe (`UNAOS_SMPPROBE`, code-only; bench Peter-attended)

JM5's metal verdict isolated the failure to the *first* PSCI `CPU_ON`: every PSCI query
(`AFFINITY_INFO`) returns cleanly on silicon, but the first `CPU_ON` raises a fatal Tegra CBB-fabric
RAS Uncorrectable Error inside BL31/MCE and powers the box off. This arc ships **instrumentation to
discriminate §JM5-result's four ranked hypotheses** — not a fix and not a bench. The deliverable is a
default-OFF probe knob plus a pre-registered A-B-A runbook (`unaos/scripts/orin-smp2-bench.md`); the
bench is Peter-attended and power-fault boots are DATA.

**The knob (`arch/aarch64/smpprobe.rs`, `tegra`+`smpprobe` gated).** `UNAOS_SMPPROBE=<n>` selects ONE
experiment per boot, recorded to serial as grammar-checkable single-line records
(`:: tegra: SMPPROBE sel=<n> … ::`, the pi `core3probe` idiom — bounded, expected-vs-got). The whole
module and its one call site in `tegra_early_stop` (after JM4 GIC/timer/heap, before the JM6 drop) are
`#[cfg(all(feature = "tegra", feature = "smpprobe"))]`; with `smpprobe` OFF (the default) they vanish
and the tegra image is **byte-identical to baseline** (proven: two default `esp-jetson` builds hash
identical, `tegra:` count 109). The experiment is a compile-time const from
`option_env!("UNAOS_SMPPROBE")`, so each armed value is a **distinct image** (distinct hashes; cargo
rebuilds on the env change) — the operator rebuilds+reflashes per boot for the A-B-A schedule, and
every record echoes the LIVE `SEL` so the operator VERIFIES which experiment ran before trusting a
boot. A `static` fn-pointer table + `black_box(SEL)` keep every experiment's strings linked regardless
of `SEL`, so any armed image has the SAME **`tegra:` count = 142** (109 baseline + 33 probe strings).

**Safety (RIDER (b) — probe-only).** No experiment writes fuses, BCT/EEPROM, UEFI variables, MB1/MB2
storage, or persistent MCE/firmware config. Queries are read-only SMCs / system-register reads; the
`CPU_ON`-issuing experiments (3, 5) command a *volatile* core-power action (what JetPack's OS does
every boot) and write no persistent state. H4 (caller-EL) is recorded **BLOCKED-BY-DESIGN** — its
discrimination cannot be reproduced from our minimal EL2 kernel (see the table).

**Pre-registered prediction table (RIDER (a)).** Written BEFORE any bench; the runbook carries it
verbatim. `knob → hypothesis → predicted serial record → predicted box behavior`:

| knob | hypothesis / role | issues `CPU_ON`? | predicted serial record | predicted box behavior |
|---|---|---|---|---|
| **0** | CONTROL — `AFFINITY_INFO` topology sweep (Aff2 0–3 × Aff1 0–3) + redistributor walk | no | `sel=0 slot aff=… AFFINITY_INFO=<0/1/2 or −>` for each slot; the fused cores report valid (0/1/2), unpopulated slots return −INVALID_PARAMS; `present=<k>` | clean boot → CAPSTONE (the control) |
| **1** | **H1** MCE/BPMP coordination — census what BL31 advertises | no | `PSCI_VERSION=…`; `FEATURES(CPU_ON)=<r>`; `FEATURES(AFFINITY_INFO)`; `MIGRATE_INFO_TYPE=<r>` | clean boot → CAPSTONE. **Read:** if `CPU_ON` is advertised (`≥0`) yet still faults, the failure is inside Tegra's `CPU_ON` impl (consistent with the MCE-coordination story), not an unrecognized call |
| **2** | **H2** latent/poisoned RAS surfaced by the first EL3 barrier — read RAS error records BEFORE any `CPU_ON` | no | `ID_AA64PFR0.RAS=<f>`; then per record `ERXSTATUS=… V=<b> UE=<b> ERXADDR=… ERXMISC0=…` | clean boot → CAPSTONE. **Read:** a pre-existing `V=1`/`UE=1` record supports H2; all-clean weakens it |
| **3** | **H3** entry-point-high — `CPU_ON` to the first present secondary with a LOW (2 GiB sentinel) entry PA | **yes** | `sel=3 target aff=… entry=0x80000000 … issuing CPU_ON`; then either a RAS fault (no further record) or `CPU_ON RETURNED ret=<r> — SURVIVED` | **RAS fault + power-OFF** if H3 false (fault precedes the fetch); SURVIVAL ⇒ H3 candidate |
| **4** | **H4** caller-EL — **BLOCKED-BY-DESIGN** | no | `sel=4 exp=el1-caller BLOCKED-BY-DESIGN`; `reason=SMC from NS-EL1 vs NS-EL2 hits the same BL31 handler; JetPack's difference is its boot-time ATF handshake, not the runtime caller EL — not reproducible from our EL2 kernel` | clean boot → CAPSTONE (records the block) |
| **5** | **H3 reference / baseline reproduction** — `CPU_ON` to the first present secondary at the HIGH (~9.5 GiB kernel) entry PA of `_smpprobe_park` | **yes** | `sel=5 target aff=… entry=0x25e……(HIGH) … issuing CPU_ON` then a RAS fault (no further record) or `CPU_ON RETURNED ret=<r> — SURVIVED` | **RAS fault + power-OFF** (the JM5 wall, isolated to one core). exp3 vs exp5 differ ONLY in the entry PA: same fault ⇒ H3 refuted |

exp3/exp5 both gate the `CPU_ON` behind an `AFFINITY_INFO` presence check (the JM5 attempt-1 lesson:
a `CPU_ON` to a fuse-disabled phantom is itself a fatal RAS) and target exactly ONE secondary (minimal
blast radius), with the full enumeration dumped before the call so the record survives the power-off.

**Gate (this executor).** `./arroyo check` green both arches ±`tegra`; `test-arm 22` MISSION SUCCESS;
GICv3 `test-arm 40` CAPSTONE 6/6 + 3/3 secondaries (smp_virt untouched); `kernel8-test` 0-FAIL;
`UNAOS_HUBSTORAGE` x86 MISSION SUCCESS; `esp-jetson` links, `tegra:` count 142 armed / 109 off
(byte-identical off). The bench closes at Peter's window with LC-orin per the runbook.

### ORIN-SMP-3 — the real 6-core Orin bring-up (`UNAOS_TEGRASMP`, knob-gated; bench Peter-attended)

ORIN-SMP-2's attended bench proved the wall of §JM5-result is GONE on current firmware — `CPU_ON`
returns `ret=0` and the box stays healthy on UEFI `t23x_general 39.2.0-gcid-45755727` (2026-06-01).
This arc wires the tegra SMP kick-off that the born-fixed §ORIN-SMP bring-up was waiting on: a
default-OFF `UNAOS_TEGRASMP=1` build-time knob that, when armed, brings every real Orin core online
via PSCI `CPU_ON` after JM4 and before the JM6 drop. Default OFF, the whole kick-off and its `/cpus`
enumerator vanish and the tegra image is **byte-identical to baseline** (two default `esp-jetson`
builds hash identical, `tegra:` count 109 unchanged). The METAL verdict is the attended Orin bench
(`unaos/scripts/orin-smp3-bench.md`); QEMU cannot model the Tegra machine, so QEMU here is
regression-only (the shared `smp_virt` GICv3 path stays 3/3 + CAPSTONE 6/6).

**Presence + table (M1).** The target list is produced by `fdt_tegra::cpu_affinities` from the
firmware DTB `/cpus` walk ALONE (a direct `cpu@…` child's `reg` = its MPIDR affinity, cell count from
`/cpus/#address-cells`; converted to the packed GICR-contiguous form). `start_secondaries`
builds the dense linear-index → affinity table (BSP = `gic::this_affinity()` at index 0, each other
`/cpus` core at 1..N in DTB order), publishes it via the existing `AFF_BY_INDEX`/`N_CORES_PUB` Release
protocol, and prints each enumerated core's affinity to serial (the bench evidence). If `/cpus` names
nothing (unmapped/malformed DTB, or a headless handoff without one) it STOPs single-core — never a
phantom start.

**Kick-off (M2).** `start_secondaries` runs from `tegra_early_stop` after JM4 (GIC-600 +
generic timer + heap + SMC all live) and **before** the JM6 EL2→EL1 drop, so the BSP is still at EL2.
It `CPU_ON`s each `/cpus`-named secondary at the `_secondary_start_virt` stub with the linear index as
context id; each secondary runs the **born-fixed** `__secondary_rust_virt` path (re-derive the index
from live `MPIDR_EL1` full affinity post-MMU, never the MMU-off-spilled context id — §ORIN-SMP). A
bounded ~500 ms per-core wait gates readiness; a core that misses = WARNING + continue (the graceful
pre-fix mode, never a hang). Expected serial: `AARCH64 SMP: AP <n> online (aff=…)` ×5 + the BSP↔AP SGI
proofs, then the boot core proceeds to the JM6 EL1 drop + CAPSTONE.

**EL regime — no divergence needed (brief point 4).** PSCI wakes a secondary at the *caller's* EL. The
kick-off precedes the JM6b drop, so the BSP is at EL2 and the secondaries wake at EL2 and replay the
BSP's live EL2 regime through `SEC_CTX`/`enable_mmu_virt` — exactly the state the shared `smp_virt`
path already captures. The JM6b EL1-precise twin table (`L1_EL1`) is the boot core's *post-drop*
regime; it is not on the secondaries' path, and no tegra `SEC_CTX` variant is required. (The stub's
`CurrentEL != 2` guard still parks any AP a firmware monitor unexpectedly dropped to EL1, which the
BSP observes as a clean `CORE_READY` timeout.)

**RIDER 3 — the oracle discrepancy (hard-won, silicon-measured; do not re-litigate).** On the 6-core
Orin Nano three "presence" sources DISAGREE, and only one is trustworthy:

* **`AFFINITY_INFO`** answers a *valid* state (0/1/2) for **12** affinity slots — the die's full
  12-core layout — even though only 6 are fused in. It is a firmware topology table, NOT a fused-SKU
  presence oracle. Trusting it re-opens the JM5 attempt-1 wall: a `CPU_ON` to a fuse-disabled phantom
  is a fatal Tegra CBB-fabric RAS Uncorrectable Error that powers the box off.
* **The GIC-600 redistributor walk** exposes **8** frames (the die's core slots) — also more than the
  6 real cores.
* **The DTB `/cpus` node**, which NVIDIA's UEFI populates from the *fused* SKU, names exactly the **6**
  present cores.

So ORIN-SMP-3's target list is sourced from `/cpus` ALONE (RIDER 1): no code path issues `CPU_ON` to
an affinity absent from that enumeration — not from `AFFINITY_INFO`, not from the GICR walk, not from
a hardcoded list. `cpu_affinities` is the single provable producer (FDT walk only; the review lens
verifies). The fuse-disabled-`CPU_ON` question stays UNTESTED and is not retested by accident — only a
pre-registered leg (Peter) may probe it later.

**RIDER 2 — firmware precondition.** The bench card asserts the UEFI build line
(`t23x_general 39.2.0-gcid-45755727`, or newer Peter-acknowledged) as a precondition; a
downgraded/different firmware = STOP before any `CPU_ON` (the wall may still stand there). The
kick-off's first serial line restates it so the transcript self-documents.

**String-count note.** Unlike ORIN-SMP-2's probe (whose records are `:: tegra: …` → count 142), the
kick-off's records use the `:: AARCH64 SMP: ORIN-SMP-3 …` family (the `smp_virt` convention), so the
armed image's `tegra:` count is **109 — unchanged from baseline**. Validate the armed image by the
distinct ELF hash + the presence of `ORIN-SMP-3` strings, NOT by the `tegra:` count (which is
identical off and on).

**Gate (this executor).** `./arroyo check` green (both arches) + `UNAOS_TEGRA=1` + `UNAOS_TEGRA=1
UNAOS_TEGRASMP=1`; `test-arm 22` MISSION SUCCESS; GICv3 `test-arm 40` CAPSTONE 6/6 + 3/3 secondaries
(the shared `smp_virt` path is byte-untouched); `kernel8-test` 0-FAIL; `UNAOS_HUBSTORAGE` x86 MISSION
SUCCESS; `esp-jetson` links (built LAST), knob-off byte-identity proven (two default builds hash
identical, `tegra:` 109). The metal verdict is the attended bench with LC-orin + Peter.

### ORIN-SMP-4 — the woken core's EXECUTION BISECT (`UNAOS_SMPPROBE=10..16`, knob-gated; bench Peter-attended)

The SMP-3 attended bench (§ORIN-SMP-3 STOP record) DISCRIMINATED the wall: on UEFI 39.2.0 firmware
`CPU_ON` itself works (the SMP-2 exp5 park survived, ret=0), but waking the SAME core (aff
`0x00000100`) into the real `smp_virt::_secondary_start_virt` RAS-faults ×2 reproducibly (IOB Status
`0xe4000612`, SERR=0x12 slave-error, IERR=CBB-0x6, ADDR `0x8000000000000200`, + ACI, box reset) BEFORE
the BSP prints the `CPU_ON` result. So the fault is driven by the woken core's EARLY EXECUTION — some
access in our secondary path is rejected by the Tegra CBB fabric. ORIN-SMP-4 is the pre-registered
**execution bisect** that brackets which access, one leg per boot.

**Mechanism (`arch/aarch64/smpprobe.rs`, extends the `UNAOS_SMPPROBE` probe).** Each leg 10..16 wakes
ONE `/cpus`-named core into a MINIMAL entry stub that adds exactly ONE variable over the previous leg,
then parks in WFE. Because a secondary's UART is unarbitrated on metal (the pi core3probe lesson), the
woken core **never prints**; it raises a per-leg **CHECKPOINT** flag — a plain store of `0x5304_000<leg>`
+ `DC CVAC` to the Point of Coherency (the spin-table-slot idiom, MMU-off-safe) — that the BSP polls
under a bounded ~500 ms deadline (invalidate-then-read). A raised checkpoint = the leg SURVIVED; a RAS
power-off before the poll completes = the leg faulted and NAMES the rejected access; a bounded timeout
with the box still up = a wrong-EL park or hang. All evidence is BSP-side serial (`:: tegra: SMPPROBE-4
… ::`).

The bisect is **self-contained** in `smpprobe.rs` (its own single 64 KiB stack, its own captured EL2
regime `ProbeRegs`, its own checkpoint, its own entry stubs) so the working SMP-3 path in `smp_virt.rs`
stays **byte-untouched** — the diagnostic cannot perturb the code it measures. Leg 16 replicates the
tail of `__secondary_rust_virt` (percpu + GICv3 secondary bring-up + the SGI ping) from the same public
building blocks (`exceptions::install`, `percpu::init`, `gic::init_secondary_v3`/`enable_sgi`/`send_sgi`)
rather than calling the real entry, preserving that byte-identity.

**The legs (one variable each, measured relative to leg 10):**

| knob | variable added over the previous leg | woken-core EL/MMU | evidence |
|---|---|---|---|
| **10** | CONTROL — the exp5 park shape + the checkpoint store (no SP, no regime) | EL2, MMU off | checkpoint `0x53040000A` |
| **11** | +SP into `PROBE_STACK` + push/pop one frame (MMU-off DRAM writes) | EL2, MMU off | checkpoint `0x53040000B` |
| **12** | +regime replay: `HCR/CPTR` then `MAIR/TCR/TTBR0_EL2` (SCTLR NOT written) | EL2, MMU off | checkpoint `0x53040000C` |
| **13** | +MMU: `tlbi alle2` + `SCTLR_EL2` write (MMU ON) + isb | EL2, MMU **on** | checkpoint `0x53040000D` |
| **14** | +`exceptions::install()` (per-core EL2 vectors) | EL2, MMU on | checkpoint `0x53040000E` |
| **15** | +GICR: `this_cpu_redistributor()` + ONE `GICR_WAKER` read — **PRIME SUSPECT** | EL2, MMU on | checkpoint `0x53040000F` |
| **16** | full: +percpu + GICv3 secondary bring-up + IPI SGI (real-path replica) | EL2, MMU on | checkpoint `0x530400010` + AP→BSP SGI |

**Leg 15 is the prime suspect** (RIDER 5): the GIC-600 exposes 8 redistributor frames on a 6-core part,
and the SMP-3 fault ADDR `0x8000000000000200` smells like an MMIO window. Leg 15 is the first leg to
touch the target's GICR frame. The read is bounded to ONE `GICR_WAKER` load (the redistributor is NOT
woken — `GICR_WAKER` is never written) and the BSP **computes + prints the exact frame + `GICR_WAKER`
MMIO address BEFORE any `CPU_ON`** (via `gic::redistributor_frame_for_affinity` + `GICR_WAKER_OFFSET`),
so the prediction names the address under test. Tegra GICR base `0x0F44_0000`, 4-frame stride
`0x4_0000`; `GICR_WAKER` at `frame + 0x14` (the BSP line reports the resolved value for the target).

**Predictions (RIDER 2 — one variable per leg, written BEFORE any boot; a contradicted prediction
STOPs the sitting):** legs 10..14 all SURVIVE (their checkpoints raise, box stays up) — they replay only
per-core CPU state the SMP-2/JC2 path already exercised. Leg 15 is the expected fault (RAS power-off
before its checkpoint) if the rejected access is the GICR MMIO. Leg 16 runs LAST and only if 10..15 all
survived (otherwise the first faulting leg already named the access and 16 is SKIPPED); it is predicted
to reproduce the SMP-3 fault, closing the bracket. Leg 10 runs FIRST every sitting (RIDER 1).

**Probe-only (RIDER 4)** and **DTB-only presence (RIDER 5):** the woken core touches ONLY its own stack,
the `SEC_CTX`-named regime registers, its own GICR frame (leg 15, one read), and the checkpoint — no
fuse/persistent-state writes; the single target is the first non-BSP core from the DTB `/cpus` list
(`fdt_tegra::cpu_affinities`, cfg-widened to `any(tegrasmp, smpprobe)`), never `AFFINITY_INFO`/GICR walk.

**String-count / byte-identity note.** Like ORIN-SMP-3, armed images differ from baseline; the default
(knob-off) `esp-jetson` is byte-identical across rebuilds (`tegra:` 109; the new `gic.rs` probe helpers
are dead-code-eliminated from the default image — verified absent by `nm`). Armed values 10..16 are
distinct kernels (`UNAOS_SMPPROBE` is a compile-time const); validate an armed image by its distinct ELF
hash + the presence of `SMPPROBE-4` strings.

**Gate (this executor).** `./arroyo check` green (both arches) + `UNAOS_TEGRA=1` + `UNAOS_TEGRA=1
UNAOS_SMPPROBE=<n>` + `UNAOS_TEGRA=1 UNAOS_TEGRASMP=1`; `test-arm 22` MISSION SUCCESS; GICv3 `test-arm 40`
CAPSTONE 6/6 + 3/3 secondaries (the shared `smp_virt` path is byte-untouched); `kernel8-test` 0-FAIL
(34 PASS); `UNAOS_HUBSTORAGE` x86 MISSION SUCCESS; knob-off byte-identity proven (two default builds hash
identical, `tegra:` 109); 7 armed leg tars staged. The metal verdict is the attended bench with LC-orin
+ Peter (runbook `scripts/orin-smp4-bench.md`).

### ORIN-SMP-5 — the RESIDUE legs (`UNAOS_SMPPROBE=17..20`, knob-gated; bench Peter-attended)

The ORIN-SMP-4 sitting (2026-07-15 attended) came back **7/7 legs survived**: legs 10..15 matched
their predictions EXACTLY (leg 15's `GICR_WAKER @ 0xf460014` read survived — the prime suspect was
INNOCENT), and **leg 16's full-path replica survived AGAINST its prediction** — checkpoint
`0x53040010`, `AP -> BSP SGI OK (BSP ipi 1 -> 2)`: the first live UnaOS AP on Orin silicon. The
SMP-3 fault was therefore **NOT reproduced** by the replica. So the SMP-3 trigger lives in what leg 16
deliberately **omitted** vs the real `__secondary_rust_virt` flow. ORIN-SMP-5 adds four RESIDUE legs,
each still "leg-16 shape + exactly one restored real-path element," in the same self-contained
`smpprobe.rs` machinery (same stack / regime / checkpoint / entry-stub idiom; `smp_virt.rs` stays
byte-untouched).

**The residue legs (checkpoint tag continues the `0x5304_00<leg>` family — leg 17 = `0x53040011`):**

| knob | residue element restored over leg 16 | checkpoint | notes |
|---|---|---|---|
| **17** | +ONE `serial_println!` from the WOKEN CORE (UART MMIO + `SERIAL_PORT` console spinlock from a secondary) — the "AP online" print the bisect deliberately forbade | `0x53040011` | PRIME residue suspect. The print runs BEFORE the checkpoint store, so a rejected UART/spinlock access RAS-powers-off before `0x53040011`. The AP uses the SAME bounded-TXFF `serial_println!` path as the BSP (no new UART code); the BSP names the UARTC base `0x0C28_0000` before `CPU_ON`. |
| **18** | +the real **WFI** idle tail (the replica parks in WFE; the real secondary parks in WFI) | `0x53040012` | Checkpoint is raised BEFORE the WFI, so survival is recorded regardless; the core is not expected to return. |
| **19** | leg-16 shape on a **CLUSTER-1** core (DTB aff `0x0001_0200`) instead of `0x00000100` | `0x53040013` | Crosses a CCPLEX cluster boundary (per-cluster MCE/BPMP coordination). STOPs with no `CPU_ON` if `/cpus` does not name `0x00010200` (RIDER 5 — DTB-only presence). BSP prints the resolved cluster-1 GICR frame before `CPU_ON`. |
| **20** | the real **5-core wake SEQUENCE** — every non-BSP `/cpus` core woken leg-16-shape, IN DTB ORDER, one at a time | `0x53040014` (per core) | Runs LAST and only if 17..19 all survived. Tests whether the fault is driven by multi-core concurrency (SMP-3 woke five; the single-core legs woke one). A RAS power-off mid-sequence — the pre-`CPU_ON` line names which core was under the gun — is the verdict. |

**Predictions (RIDER 2 — written BEFORE any boot; a contradicted prediction STOPs the sitting).** The
first residue leg to RAS-power-off NAMES the residual trigger and STOPs the sitting there (that fault
IS the located wall). If all four survive, the SMP-3 fault is not reproduced by any single restored
element — pointing to timing/ordering/concurrency, a follow-up arc. Leg 17 is the leading fault
candidate (the secondary's console access). Legs 18 (WFI) is expected benign. Leg 19 (cluster-1) and
leg 20 (5-core sequence) are the two remaining fault candidates if 17 survives. Full pre-registered
prediction table + the schedule live in `scripts/orin-smp5-bench.md`.

**Gate (this executor).** `./arroyo check` green (both arches, knob-off) + `UNAOS_TEGRA=1
UNAOS_SMPPROBE=17..20` all compile; knob-off byte-identity proven (two default `esp-jetson` builds hash
identical `17bc4e7a…`, `tegra:` 109, zero `SMPPROBE-5` strings); armed images 17..20 are distinct
kernels carrying `SMPPROBE-5` strings (validate by ELF hash + `strings | grep SMPPROBE-5` + the LIVE
`sel=<n>` on the first serial line); `test-arm 22` MISSION SUCCESS; GICv3 `test-arm 40` CAPSTONE 6/6 +
3/3 secondaries (shared `smp_virt` byte-untouched); `kernel8-test` 0-FAIL (34 PASS); `UNAOS_HUBSTORAGE`
x86 MISSION SUCCESS; 4 armed leg tars + the knob-off DEFAULT staged. The metal verdict is the attended
bench with LC-orin + Peter (runbook `scripts/orin-smp5-bench.md`).

**⚡ SITTING VERDICT (2026-07-16 attended, Peter + LC-orin; serial
`~/unaos-bench/jetson-serial-2026-07-16-smp5sitting.log`; firmware precondition `t23x_general
39.2.0-gcid-45755727` asserted on every boot; all boots flashed from the staged tars, on-stick ELF
hash verified against the MANIFEST before each boot): ALL FOUR RESIDUE LEGS SURVIVED — the sitting
ran the full schedule with ZERO RAS faults.**

- **RIDER-1 re-confirm (leg 16):** survived byte-perfect — `CPU_ON ret=0` on `0x00000100`,
  `CHECKPOINT REACHED (0x53040010)`, `AP -> BSP SGI OK (BSP ipi 1 -> 2)`.
- **Leg 17 (AP print — the PRIME suspect): SURVIVED, suspect INNOCENT.** The woken core's own
  `:: … sel=17 [AP] woken core online … ::` line arrived intact on the wire, then checkpoint
  `0x53040011` + SGI OK. The secondary's console access (UART MMIO + `SERIAL_PORT` spinlock) is not
  the wall.
- **Leg 18 (WFI tail): SURVIVED as predicted** — checkpoint `0x53040012`, SGI OK, box up.
- **Leg 19 (cluster-1): SURVIVED — the first cluster-1 core ever online.** BSP named GICR frame
  `0xf500000` (`GICR_WAKER @ 0xf500014`) pre-`CPU_ON`; `ret=0` on `0x00010200`, checkpoint
  `0x53040013`, SGI OK across the cluster boundary.
- **Leg 20 (the real 5-core sequence): SEQUENCE DONE — 5/5.** All five DTB secondaries
  (`0x100`, `0x200`, `0x300`, `0x10200`, `0x10300`) each reached checkpoint `0x53040014` + SGI OK,
  in order, one boot. **Every core on the part has now run UnaOS code.**

**Verdict per the pre-registered decision table: the SMP-3 fault is reproduced by NO restored
element, singly or (leg 20) sequentially combined. The residual trigger is
timing/ordering/concurrency — or the real `_secondary_start_virt` entry shape itself — and that is
the follow-up arc's bisect target.** This is the table's "all four survive" branch: a real,
informative outcome, not a null. Bench-rig note for the record: two early boots were discarded for
capture faults on the HOST side (a baud-reset garble, then two processes splitting the serial byte
stream — kill stale readers BY DEVICE before trusting a capture); evidence starts at the clean
RIDER-1 boot. Default image restored to the boot stick at close (`17bc4e7a…`, `tegra:` 109).

### VUGFIX — reviving vug's meters on the timerless tegra EL1 (`arch::ms()` fallback + honest meter count; bench Peter-attended)

Peter's post-SMP-5 shell poke (2026-07-16) showed the `vug` demo on the Orin with two defects: blank
render **ms/fps**, flat CPU-load bars, an unthrottled spinner, and a CPU meter claiming **8 cores** on
the 6-core part. Two independent root causes, both tegra-only.

**Root cause A — timerless EL1 freezes `arch::ms()`.** By design the Orin's EL2→EL1 drop disables the
physical timer (`CNTP_CTL=0`, JD3; `timer::set_not_live`), so the timer IRQ never fires at EL1 and
`timer::ticks()` is frozen at 0. `arch::ms()` was `ticks()*4` → stuck at 0, so `vug`'s 200 ms readout
window (`dt >= 200`) never elapsed (the fps/ms readout, the load fraction, AND the demo-core pulse
fallback all sit behind that window) and the render loop had no pacing. `date -s`/JD17 is a *separate*
clock service and was correctly disproven as the culprit.

*Fix:* a `tegra`-gated `ms()` fallback. When the timer is not live (`!timer::is_live()`, always the
case on the current tegra EL1 drop), derive ms from the free-running virtual counter,
`CNTVCT_EL0 / (CNTFRQ_EL0/1000)` — the SAME interrupt-flag-independent timebase `now_cycles()` already
uses to bound hardware busy-waits, so **no new hardware is touched**. `CNTFRQ==0` guards to 0. When the
timer *is* live the heartbeat form (`ticks()*4`) is kept so the two paths agree. With `ms()` alive the
existing 200 ms window, fps/ms readout, load fraction and demo-core fallback all revive on their own —
no `vug` render-loop rework.

**Root cause B — the meter DISPLAYED the array-headroom bound, not the real core count.**
`sched::meter_cpu_count()` returned `percpu::NUM_CPUS`, which is `8` under `tegra` (JM5 sized the
per-CPU array to the part's 8 GICR frames + headroom). The Orin Nano's DTB `/cpus` names **6**
Cortex-A78AE cores (the hard-won SMP-2/SMP-3 oracle: GICR frames and `AFFINITY_INFO` both over-count;
only `/cpus` is truthful).

*Fix:* a `tegra`-gated `percpu::METER_CPU_COUNT = 6` that `meter_cpu_count()` DISPLAYS on tegra;
`NUM_CPUS` stays the array bound everywhere (`meter_cpu_ticks` still caps at it; 6 ≤ 8 keeps every read
in range). It is a **compile-time** count, not a runtime `/cpus` walk, because the default tegra boot is
single-core and performs no runtime enumeration (that lives only on the `tegrasmp` probe path;
`smp_virt::N_CORES_PUB` is 0 on the default boot), and threading the DTB pointer to the meter read path
would need an out-of-lane boot-path change (`main.rs`) — outside this arc's lane.

**Byte-identity rule (the load-bearing constraint).** The whole change is `tegra`-gated AND
line-count-preserving in the shared files (both `cfg` folds live on a single source line; the new const
is appended at EOF), specifically so the pi/virt binaries — and their serial-log addresses — stay
byte-identical. Proven: the pi `kernel8.img` (objcopy flat) hashes **identical** base-vs-HEAD; the virt
`test-arm` kernel's raw `.text`/`.rodata`/`.data` and its full objcopy `-O binary` loadable image hash
**identical** base-vs-HEAD (the full ELF differs only in non-loaded DWARF `.debug_*`, which records the
changed source text and shifts later section file offsets — it does not reach the running kernel).

**Gate (this executor).** `./arroyo check` green (both arches, knob-off AND `UNAOS_TEGRA=1`);
`test-arm 22` MISSION SUCCESS; GICv3 `test-arm 40` CAPSTONE 6/6 + 3/3 secondaries; `kernel8-test`
0-FAIL (34 PASS); `UNAOS_HUBSTORAGE` x86 MISSION SUCCESS; `esp-jetson` links, `tegra:` 109 (unchanged —
no new serial prints). QEMU cannot model the tegra timerless drop, so the verdict is the attended Orin
bench (LC-orin + Peter): expected metal outcome = `vug` shows live fps/ms/load, the CPU meter reads
**6** cores, and the bars move.
### ORIN-SMP-6 — the LAST-DIFFERENCES legs (`UNAOS_SMPPROBE=21..23`, knob-gated; bench Peter-attended)

The ORIN-SMP-5 sitting (2026-07-16 attended) acquitted every RESIDUE element — AP serial print (17),
WFI tail (18), cluster-1 bring-up (19), and the serialized 5-core sequence (20; 5/5 online, every
core on the part has run UnaOS) — while SMP-3 (the real `tegrasmp` bring-up) still RAS-faulted ×2
(IOB SERR=0x12 / CBB-0x6 / ADDR `0x8000000000000200`) BEFORE the first `CPU_ON` result printed.
Exactly **two differences** remain between everything acquitted and the faulting SMP-3 flow, and
ORIN-SMP-6 takes them one variable per leg:

1. the **REAL `_secondary_start_virt` entry** — the real stub code + the real per-CPU
   `SECONDARY_STACKS` slot + the real `__secondary_rust_virt` (MMU replay, MPIDR-derived index,
   AP-online print, `CORE_READY`, AP→BSP ping, WFI park) — vs the probe's replica stub;
2. **RAPID-FIRE wake concurrency** — SMP-3 issues all five `CPU_ON`s in a tight loop — vs leg-20's
   park-before-next serialization.

**Lane amendment (Maestro-granted 2026-07-16).** Feeding the real entry requires the real path's
private publication state, so `smp_virt.rs` gained EXACTLY one `smpprobe`-gated (plus `tegra`)
publish-only API + one read accessor — `probe_publish_real_path(aff_by_index) -> entry_pa`
(the exact `start_secondaries` pre-`CPU_ON` publication: BSP affinity + SGI-0 enable, EL2 ctx
capture + clean-to-PoC, `SECONDARY_STACKS` clean+invalidate, `AFF_BY_INDEX`/`N_CORES_PUB` Release;
**no `CPU_ON` inside**) and `probe_core_online(idx)` (the `CORE_READY` Acquire read). Both are
compiled out knob-off — the default image stays byte-identical to baseline (re-proven this arc).

**The legs (leg-22 slots carry the core index in byte 1 — `0x5304_0116..0x5304_0516`):**

| knob | the ONE variable | evidence channel | notes |
|---|---|---|---|
| **21** | REAL entry × ONE core (`0x00000100`, ctxid 1) | the real path's own signals: the AP's `:: AARCH64 SMP: AP 1 online … ::` print (EXPECTED — this leg is deliberately not probe-silent), `CORE_READY[1]`, AP→BSP SGI | SMP-3 died before core 1's `CPU_ON` result printed — this leg alone may name the wall. Publication via the granted API; every address printed BSP-side pre-`CPU_ON`. |
| **22** | RAPID 5-core burst × the known-safe replica stub (`_smpprobe_leg22`: leg-16 shape + per-core stacks `PROBE_STACKS6` + per-core checkpoint slots) | per-core slots `0x5304_01xx16` polled AFTER the burst | The full plan (every target/entry/slot value) prints BEFORE the first `CPU_ON`; the burst itself is print-free (back-to-back, faster than SMP-3's own print-per-call loop). Pure concurrency on acquitted code. |
| **23** | REAL entry × RAPID 5-core — SMP-3 replayed under instrumentation | `CORE_READY[1..5]` polled after the print-free burst; AP-online prints expected ×5 | Runs LAST, only if 21 AND 22 both survived on the bench (runbook-gated; the image is always staged). |

**Predictions (RIDER 2 — pre-registered in `scripts/orin-smp6-bench.md` BEFORE any boot).** The 2×2
of {entry shape} × {concurrency} is fully covered by legs 20 (serialized/stub, survived), 21, 22, 23:
whichever leg faults FIRST names the trigger axis; if 21 and 22 both survive and 23 faults, the wall
is the *conjunction*; if all three survive, SMP-3's fault is not reproduced under instrumentation at
all (a boot-state/ordering delta vs the `tegrasmp` flow — e.g. the kick-off's surrounding context —
becomes the target). A leg that faults where survival was predicted = STOP the sitting.

**Gate (this executor).** `./arroyo check` green (both arches, knob-off) + `UNAOS_TEGRA=1
UNAOS_SMPPROBE=21/22/23` all compile; knob-off byte-identity re-proven post-amendment (two default
`esp-jetson` builds hash identical, zero `SMPPROBE-6` strings knob-off); `test-arm 22` MISSION
SUCCESS; GICv3 `test-arm 40` CAPSTONE 6/6 + 3/3 secondaries (the no-behavior-change proof for the
`smp_virt.rs` amendment); `kernel8-test` 0-FAIL; `UNAOS_HUBSTORAGE` x86 MISSION SUCCESS; 3 armed leg
tars + the knob-off DEFAULT staged. The metal verdict is the attended bench with LC-orin + Peter
(runbook `scripts/orin-smp6-bench.md`).

**⚡ SITTING VERDICT (2026-07-16 attended, Peter + LC-orin; serial
`~/unaos-bench/jetson-serial-2026-07-16-smp6sitting.log`, 11 boots; firmware
`39.2.0-gcid-45755727` asserted per boot; every image hash-verified on-stick pre-boot):**

- **RIDER-1 leg-16 re-confirm: PASS** (checkpoint `0x53040010`, SGI OK).
- **Leg 21 (REAL entry × one core): SURVIVED — the real entry shape is INNOCENT.** First run of the
  production secondary path on Orin silicon: `CPU_ON ret=0` → the genuine `_secondary_start_virt` →
  full `__secondary_rust_virt` → the real path's own `:: AARCH64 SMP: AP 1 online (aff=0x00000100) ::`
  → `CORE_READY[1]` → AP→BSP SGI OK.
- **Leg 22 (rapid 5-core burst × stub): SURVIVED — pure wake concurrency is INNOCENT.** Five
  back-to-back `CPU_ON`s (all ret=0, box up through the print-free burst), all five per-core slots
  reached (`0x53040116..0x53040516`), `RAPID SEQUENCE DONE — 5/5`.
- **Leg 23 (REAL entry × rapid 5-core — the SMP-3 replay): UNANSWERED — blocked by a NEW, distinct
  wall.** The leg-23 IMAGE faulted **4-for-4** in ordinary EARLY BOOT, before the probe ever
  dispatched (no `sel=23` line on any attempt).
- **NEW WALL, characterized (its own arc, not SMP):** RAS SNOC `SERR=0xd` "Illegal address
  (software fault)" + IERR Carveout Uncorrectable `0x3`, paired ACI `SERR=0x4` IERR FillWrite `0x9`;
  **fixed fault ADDR `0x800000027767dc80`** (once `+0x200`) — beyond the 8 GiB DRAM top — fires at
  the xHCI `JB9i` inherited-slot-eviction step (`DISABLE_SLOT 1..8` drained is the last line).
  **Image-layout-correlated:** leg-23 image 4/4 faults; leg-21 and leg-22 images 1/2 each (clean on
  retry); leg-16 image 0/1; 0/19 boots across all prior sittings. **Keyboard EXONERATED** (fault
  reproduced with nothing on the bus but the boot stick). Echoes the Pi CORE3 build-layout
  correlation, in xHCI clothing: something layout-dependent decides whether the takeover-phase DMA
  hits the carveout, with a deterministic bad address when it does.

**SMP conclusion: the SMP-3 discrimination space is down to (a) the CONJUNCTION (real entry × rapid
5-core — leg 23's still-open question) or (b) boot-state context around the real `tegrasmp`
kick-off. Every single-variable suspect is now acquitted on silicon. The immediate next experiment
is the XHCI-carveout arc's relink test (a rebuilt leg-23 layout likely boots — then leg 23 answers
in one boot).** Power-fault boots were pre-registered data; five DC-cut recoveries; nothing
improvised.

### JETSON-XCARVE — the xHCI-takeover carveout wall (diagnosis arc; `UNAOS_XCARVE` / `UNAOS_XCARVE_RELINK`)

The ORIN-SMP-6 sitting surfaced a wall UNRELATED to SMP: on the no-HCRST inherit path some kernel
images RAS-power-off the box in ordinary early boot, during the xHCI inherited-state takeover, and
WHETHER an image faults is decided by its build LAYOUT, not by what it does. This arc is **diagnosis
only** — it adds instrumentation and a relink experiment; no fix ships here.

**The wall (do not re-derive — 11 attended boots):** RAS SNOC `SERR=0xd` "Illegal address (software
fault)" + IERR Carveout Uncorrectable `0x3`, paired ACI `SERR=0x4` IERR FillWrite `0x9`; **FIXED fault
ADDR `0x800000027767dc80`** (once `+0x200`); fires right after `JB9i — inherited-slot eviction:
DISABLE_SLOT 1..8 issued + drained`. Image-layout-correlated: leg-23 image 4/4, leg-21/22 ~50%, 0/19
across all prior sittings. Keyboard EXONERATED (boot stick alone on the bus).

**What the address's shape says.** `0x800000027767dc80` decomposes as a 64-bit pointer whose HIGH dword
is `0x80000000` and LOW dword is `0x7767dc80`. The low part alone (`0x27767dc80`, ~9.86 GiB) sits INSIDE
the Orin DRAM window `[0x8000_0000, 0x2_8000_0000)` (2–10 GiB PA), near its top — i.e. a plausible-looking
firmware DRAM address with bit 63 (the hi-dword's bit 31) SPURIOUSLY set. That is the fingerprint of a
64-bit xHCI pointer assembled from a poisoned/flagged high half: the controller issues a FillWrite to
what it thinks is a real structure, the top bit shoves it past the 40-bit PA space, and the platform's
carveout guard kills the box as an illegal address. Because the no-HCRST takeover (JB9g) preserves the
firmware's live xHCI state, the eviction's `DISABLE_SLOT` drain rides one of these inherited pointers.

> **⚠ SUPERSESSION (2026-07-16, R19 erratum research — the paragraph above is retained as the
> sitting-era reading; do not cite it as current):** external Tegra234 RAS records refute the
> bit-63-poisoned-pointer premise — **every published Tegra234 RAS ADDR carries the
> `0x80000000_xxxxxxxx` prefix** (NVIDIA's own XUSB-carveout bug records, edk2-nvidia issue #111:
> `0x8000000472f02820`/`0x8000000272f02820`; IOB records `0x8000000003270000`,
> `0x8000000003f300c0`). Bit 63 is a **record-format artifact** (address-valid flag class), not a
> pointer high half. Current reading: the fault ADDR low bits `0x2_7767_dc80/…dc40` sit in
> carveout territory near the 8 GiB DRAM top, adjacent to the Orin NX XUSB-FW carveout in the
> #111 record, and the signature pair (SNOC Illegal-address `0xd` + Carveout `0x3` + ACI
> FillWrite `0x9`) is the platform's canonical "protected carveout was touched" record. The
> in-DRAM census/scrub null results stand unchanged; the poisoned state remains
> controller/firmware-internal. Full evidence + decode:
> `~/.claude/plans/unaos/review/unaos-orin-erratum-DRAFT.md` §3–§4.5; reported upstream as
> NVIDIA forum topic 377113.

**M2 — the inherited-pointer instrumentation (`UNAOS_XCARVE=1`).** `jb2b_attach` gained a
`#[cfg(feature = "xcarve")]` census, `jbxc_inherited_dump`, fired at attach entry BEFORE the takeover
reprograms DCBAAP/CRCR/ERST and BEFORE JB9i — so it snapshots every pointer the firmware left, and
prints even on a boot that then faults. It dumps, with a stable `JBXC:` prefix and raw 64-bit hex: the
op regs (USBCMD/USBSTS/CONFIG), DCBAAP/CRCR/ERSTBA/ERDP, every ERST entry (ring base + size), the DCBAA
base, DCBAA[0] = the scratchpad-buffer-array pointer + each scratchpad entry, and each nonzero DCBAA
per-slot device-context pointer + that slot's context state. Reads are pure CPU loads of identity-mapped,
dead-but-intact post-EBS RAM (the class JB9f already dereferences); the fault is a controller DMA WRITE,
never a CPU load, so reading is safe. Every dereference is plausibility-guarded (nonzero, `< 1<<40`);
a value that FAILS the guard — exactly the bit-63 pointer we hunt — is still PRINTED, never chased.
**Each print discriminates:** whichever line carries hi-half `0x80000000` / lo-half `0x7767dc80` names
the FillWrite's pointer class — an inherited per-slot device-context pointer (the eviction's context
write rides a poisoned firmware slot pointer), a scratchpad array/entry pointer, the inherited event
ring (ERSTBA/ring base/ERDP — a `DISABLE_SLOT` completion writeback the controller latched pre-takeover),
or CRCR (command ring). **Two census-coverage caveats (review lens, fold before the sitting so a null
Boot-1 result is read correctly):** (1) per xHCI 5.4.5 a CRCR *read* returns the Command Ring Pointer
field as ZEROS (only status bits read back) — the `JBXC: CRCR=` line cannot surface an inherited
command-ring pointer, so a command-ring culprit falls into the controller-internal bucket below, not a
named `JBXC:` line; (2) the census reads each device context's SLOT context only — the endpoint
contexts that follow it (and the transfer-ring dequeue pointers inside them) are NOT walked, so a
poisoned TR/endpoint pointer would also surface only as a null census. If NO dumped pointer carries
the hi-half, the target is a controller-INTERNAL latched pointer, an inherited command-ring pointer
(unreadable via CRCR), or an unwalked endpoint-context/TR pointer — still a finding that steers the
fix (the fix step should also widen the plausibility guard's lower bound to the DRAM base
`0x8000_0000`, lens note 2a, so a sub-DRAM inherited value is never CPU-dereferenced into the MMIO
aperture). Knob-off the whole census +
its call site vanish (byte-identical; zero `JBXC` strings; proven by two default `esp-jetson` builds
hashing equal).

**M1 — the relink experiment (`UNAOS_XCARVE_RELINK=1`).** A `#[used]` (never GC'd) inert read-only pad
static in its own `.xcarve_relink_pad` section (16 KiB of `0xA5`, never read) shifts every downstream
section, symbol, and the image's own load extent with ZERO semantic change — the takeover code is byte
identical. Measured deltas (default vs relinked-default): `.text` VMA `0x2c000 → 0x30000`, `.data`
`0xcbc80 → 0xcfc80`, `.bss` `0xd3000 → 0xd7000` — the whole image moves by `0x4000`; the pad appears
between `.rodata` and `.text` (leg-23 image shifts identically: `.text 0x2f000 → 0x33000`, `.bss
0xde000 → 0xe2000`). `.text` also grew 12 bytes on the shift — a linker veneer/`--fix-cortex-a53-843419`
artifact of moved addresses, not a code change, and immaterial to the experiment (which needs only a
layout move). Rebuilding the 4/4-faulting leg-23 image with this on tests the correlation decisively: if
the fault VANISHES or MOVES, layout correlation is proven on one image AND leg 23 unblocks (its SMP-3
replay answers in the same clean boot). Knob-off the pad vanishes (byte-identical to baseline).

**M3 — proposed fix direction (NOT implemented; its own reviewed step).** Ranked by what the diagnosis
would license: **(a)** once M2 names the pointer class, SCRUB that specific inherited structure before
JB9i — e.g. zero DCBAA[0] / re-point the scratchpad array to a valid heap page, or zero the inherited
DCBAA slot entries for 1..8 so the `DISABLE_SLOT` drain has no poisoned context pointer to write through,
or normalize the latched ERST/ERDP (clear the bit-63 hi-half) — the least-mutating write that removes the
carveout target while leaving the live Falcon untouched. **(b)** A full HCRST would clear all inherited
pointers but JB9f/JB9e proved it kills the Falcon's service loop on this firmware — NOT viable on the
inherit path. **(c)** If the relink proves pure layout correlation, a layout-pin is a fragile last
resort (it hides the poisoned pointer rather than neutralizing it); (a) is preferred. The DONE gate for
THIS arc is the diagnosis (M1 + M2) + this direction; the fix lands separately once a sitting names the
pointer. Bench runbook: `scripts/orin-xcarve-bench.md` (predictions pre-registered).

**⚡ SITTING VERDICT (2026-07-16 attended, Peter + LC-orin; serial
`~/unaos-bench/jetson-serial-2026-07-16-xcarvesitting.log`; 4 boots, media hash-verified on-stick
per boot; firmware `39.2.0-gcid-45755727`):**

- **Boot 1 (instrumented, faulted = full-value):** the `JBXC:` census printed completely
  pre-eviction, then the boot died at the wall. **NULL CENSUS** — no inherited pointer carries the
  poisoned hi-half; every dumped value sane in-DRAM (~`0x2_5f2a_x000` region): DCBAA, 3 scratchpads,
  ERST/event ring, 8 firmware slots all slot_state=3 (Configured). CRCR read `0x0` exactly per the
  5.4.5 caveat. Per the folded coverage caveats the target is THREE-WAY AMBIGUOUS: controller-internal
  latched pointer, inherited command-ring pointer (unreadable via CRCR), or an unwalked
  endpoint-context/transfer-ring pointer. **NEW FACT: the fault ADDR MOVED — `0x800000027767dc40`
  (−0x40, one context stride) on this new-layout image vs the SMP-6 era's fixed `…dc80`.**
- **Boot 2 (relinked leg-23): CLEAN through JB9i where the old layout faulted 4/4** — then the full
  leg-23 conjunction ran: 5 back-to-back real-entry `CPU_ON`s, **5/5 cores online via the REAL path**
  (both clusters, `CORE_READY[1..5]`, AP→BSP SGI OK, `RAPID REAL-ENTRY SEQUENCE DONE`), EL1 drop,
  CAPSTONE 6/6 PASS, panel live (~145–160 fps observed).
- **Boot 3 (same stick, repro sample): FAULTED at JB9i, ADDR `…dc40`** — the relink turned the
  4/4-faulter into a **~50%er**, the sibling-image pattern. **LAYOUT CORRELATION PROVEN IN BOTH
  DIMENSIONS: layout modulates the fault PROBABILITY (4/4 → ~50%) and the fault TARGET ADDRESS
  (`dc80` on all old-layout images, `dc40` on both new-layout images).** The relink does NOT
  eliminate the wall — layout-pin (M3c) is confirmed non-viable; the fix must neutralize the pointer.
- **Boot 4 (restored knob-off default `83035a8f…`): clean boot, CAPSTONE 6/6; VUG METAL WITNESS
  PASS** — live climbing fps (145→160+), meter reads 6 cores, `VUG: crystal live — 24 faces`.
  ⚠ Recorded artifact: ALL 6 load bars read pinned — parked cores (2..5, never scheduled on the
  default image) accrue no idle ticks so a busy/idle meter reads them 100%. Display-honesty
  follow-up candidate (show parked cores idle/absent), not a VUGFIX regression (fps/ms chain is the
  witness and it is live). End-restore debt paid within the sitting.

**LEG 23 VERDICT (SMP-3 close-out): the conjunction is INNOCENT.** Every code-shape suspect —
entry shape (leg 21), wake concurrency (leg 22), their conjunction (leg 23) — is now acquitted on
silicon. **SMP-3's residual trigger = boot-state context** (whatever differed on the original
SMP-3 boots: e.g. the tegrasmp kick-off's position in the boot sequence, xHCI/eviction state at
wake time — note SMP-3's fault signature was IOB `ADDR 0x8000000000000200`, ALSO a bit-63 address,
now suggestive in the carveout wall's light). Next SMP arc = a boot-state-context bisect
(proposal to Peter; do not spawn).

---

#### FIX arc — census v2 (endpoint contexts) + aimed neutralization (`UNAOS_XCARVE_SCRUB`)

The sitting's NULL census left the FillWrite target three-way ambiguous: controller-internal latched
pointer, inherited command-ring pointer (unreadable via CRCR per xHCI 5.4.5), or an **unwalked
endpoint-context / transfer-ring pointer** (the diagnosis census read slot contexts only). The FIX arc
attacks the two DRAM-visible arms of that ambiguity and disambiguates the third.

**Census v2 (`UNAOS_XCARVE=1`, unchanged feature).** `jbxc_inherited_dump` now walks each Configured
slot's ENDPOINT CONTEXTS — the class the sitting left dark. For a slot whose device-context pointer is
plausible it reads the slot context's Context Entries (dword0[31:27] = last valid endpoint DCI), then
for each DCI 1..=ctx_entries prints the endpoint context's EP State (dword0[2:0]), EP Type (dword1[5:3]),
and the raw 64-bit **TR Dequeue Pointer** (ep-ctx offset 0x08), flagging any TRDeq that fails the DRAM
window as `IMPLAUSIBLE`. The endpoint-context stride is the controller's real context size — **CSZ
(HCCPARAMS1 bit 2): 64 bytes when set, else 32** (`jbxc_ctx_size`) — a wrong stride would mis-address
every endpoint context. The plausibility guard's **lower bound is widened to the DRAM base
`0x8000_0000`** (lens note 2a; window now `[0x8000_0000, 0x2_8000_0000)`), so a sub-DRAM inherited value
is never CPU-dereferenced into the MMIO aperture — printed raw, never chased. A faulting census-v2 boot
now NAMES or exonerates the TR class on the same log.

**The aimed neutralization (`UNAOS_XCARVE_SCRUB=1`, new feature `xcarve_scrub ⇒ tegra`, default OFF).**
`jbxc_scrub_inherited` runs at the top of `jb2b_attach` right after the census — pre-takeover (so it
reads the firmware's live inherited DCBAAP/structures, not our replacements) and pre-JB9i (so the
`DISABLE_SLOT` drain finds no poisoned pointer to ride). It walks the same inherited DRAM structures and
rewrites **ONLY** the values that fail the plausibility test — bit-63 set, or outside the DRAM window:
- a poisoned DCBAA[0] scratchpad-array pointer → zero the DCBAA[0] entry; poisoned scratchpad page
  pointers → zeroed in place;
- a poisoned per-slot device-context pointer → zero that DCBAA slot entry (the `DISABLE_SLOT` drain then
  has no poisoned context to write through; that slot's endpoint contexts are not walked off a bad base);
- for a slot with a SANE device-context base, a poisoned endpoint-context TR dequeue pointer → zero the
  whole TRDeq qword (pointer + DCS).

Rules held exactly: **(a)** only values that fail the plausibility test are ever rewritten — a sane
pointer is NEVER touched (a poisoned base is recorded and left unwalked, never dereferenced); **(b)**
every rewrite prints a `JBXC-SCRUB:` line naming what, where (address), and the old raw value; **(c)** if
nothing is poisoned the scrub is a one-line no-op; **(d)** the Falcon stays untouched — the scrub writes
DRAM structures ONLY, never HCRST, never CSB, never any controller-control register (weakening the
takeover would be a STOP).

**The no-op discriminates the last bucket.** Because the scrub fires only on provably-invalid DRAM
values, if the poison is controller-INTERNAL (a latched pointer or the CRCR-unreadable command ring —
nothing visible in DRAM) the scrub **no-ops and the wall persists**. That is not a failed arc: it is the
result that CONFIRMS the controller-internal / command-ring bucket and steers the follow-up (which would
need a different lever than a DRAM scrub — e.g. a controlled command-ring reset that does not kill the
Falcon). Conversely, a `JBXC-SCRUB:` line followed by a clean boot through JB9i is the FIXED verdict and
names the exact structure that carried the poison.

Knob-off both features vanish (byte-identical to baseline; zero `JBXC` / `JBXC-SCRUB` strings; proven by
two default `esp-jetson` builds hashing equal). Bench legs pre-registered in `scripts/orin-xcarve-bench.md`.

**⚡ FIX-SITTING VERDICT (2026-07-16 attended, Peter + LC-orin; serial
`~/unaos-bench/jetson-serial-2026-07-16-xcarvefix-sitting.log`; 5 boots — census v2 boot A + 4
boots of the census+scrub-leg23 image; media hash-verified on-stick per boot; 0 RAS faults in the
whole sitting):**

- **Boot A (census v2, default layout): the TRANSFER-RING ARM IS EXONERATED.** All ~30 nonzero
  TR dequeue pointers across the 8 inherited Configured slots are sane in-DRAM (`0x2_5f19–5f2f`
  region); the only `IMPLAUSIBLE`-flagged entries are NULL (unused endpoints — a census
  display-noise nit, see note below). Clean boot, CAPSTONE 6/6.
- **Boots B1/B2 + 2 extra cuts (census+scrub on the historically-4/4 leg-23 knobs): scrub NO-OP
  4/4** ("no poisoned inherited DRAM value found"), then a clean JB9i passage EVERY boot — **0
  faults in 4 boots on this (third distinct) layout.** The confirming no-op-then-fault sample
  never arrived, so the verdict is stated at its honest strength: **every DRAM-visible inherited
  class is eliminated by direct observation (exhaustive census + 4× corroborating no-ops); the
  FillWrite target is controller-INTERNAL or the CRCR-unreadable command ring, BY ELIMINATION.**
  The DRAM-scrub lever, though verified safe on silicon, cannot reach this wall — the next fix
  proposal must target controller-side state (e.g. quiesce/normalize the inherited command ring
  by programming CRCR before the eviction, or a controller-internal-state investigation), and
  goes to Peter as a proposal.
- **Layout correlation, third angle:** three distinct layouts of the same leg-23 knobs now
  sample 4/4 (original), ~50% (relink), and 0/4 (census+scrub build) fault rates — reinforcing
  that layout decides exposure while the poisoned value itself lives outside DRAM view.
- **Incidental SMP replication:** leg 23 (real entry × rapid 5-core) ran on all 4 scrub-image
  boots — 5/5 cores online via the real path + CAPSTONE 6/6 every time. With the prior sitting,
  the SMP-3 conjunction's innocence is now replicated ×5 on silicon.
- **Census firmware-determinism confirmed:** the inherited-pointer census is bit-identical
  across all 5 boots except ERDP (the firmware event-ring dequeue advances a few entries per
  boot — expected).
- **Nit for the next probe touch (non-blocking):** the census's `IMPLAUSIBLE` flag does not
  special-case a NULL TRDeq (unused endpoint) and so flags 13 zeros per dump; the scrub
  correctly treats NULL as not-poisoned (`raw != 0` short-circuit). Cosmetic only.

---

#### CRCR-QUIESCE arc — the command-ring re-seat (`UNAOS_XCARVE_CRCRQ`)

The FIX-sitting eliminated every DRAM-visible inherited class by direct observation (exhaustive
census + 4× corroborating scrub no-ops): the FillWrite target is controller-INTERNAL or the
CRCR-unreadable command ring, by elimination. This arc attacks that last bucket with a
controller-side lever that stays inside the Falcon-safety invariant.

**The mechanism (xHCI 1.2 §5.4.5 / §4.6.1.2).** The no-HCRST takeover (JB9g) preserves the
firmware's live xHCI state. Among that state is the command ring's INTERNAL fetch pointer / dequeue
latch — the one xHCI structure whose pointer field a CRCR *read* returns as zeros (§5.4.5), so no
`JBXC:` census line can name it. The trap is a specific spec rule: **the controller loads the
Command Ring Pointer field of CRCR ONLY when the ring is stopped (CRR=0); while CRR=1 a CRCR write
moves only the CA/CS status bits and the pointer field is ignored.** **REVIEW-LENS CORRECTION
(spec + census, folded before any bench):** per §5.4.5 CRR is CLEARED whenever the controller
halts (HCH=1) — a halted controller CANNOT read CRR=1 — and both prior sittings' censuses read raw
`CRCR=0x0` at HCH=1, which (CRR = bit 3, readable) directly observes **CRR=0** on this exact
inherited state. So `init_pointers`' halted-time CRCR write DOES latch, the dropped-write theory is
REFUTED a priori, and the CA branch below is expected DEAD on this path (`CRR-before=0` every
boot). **The lever's honest value is as a CONFIRMING PROBE:** it closes the command-ring bucket by
silicon observation instead of spec argument (zero cost knob-off), and its re-seat guarantees no
un-re-seated-ring window regardless. It is NOT the likely fix; if the wall persists past it, the
target is controller-internal beyond the command ring (final bucket).

**M1 — the quiesce + re-seat (`jbxc_crcrq_quiesce`, feature `xcarve_crcrq ⇒ tegra`, default OFF).**
In `jb2b_attach`, placed AFTER the takeover programs the rings and `start()`s the controller but
BEFORE the JB9i `DISABLE_SLOT` loop — provably before the first command doorbell (`start()` rings no
doorbell; JB9i is the first). Sequence, in spec order, under a stable `JBXC-CRCRQ:` prefix:
1. Read `CRCR.CRR` (bit 3). Print `CRR-before`.
2. If `CRR=1` (ring inherited-live): issue Command Abort as ONE 64-bit write carrying OUR ring
   pointer + RCS + `CA` (bit 2) — the valid-pointer compose avoids the pre-2021 Linux null-dequeue
   abort bug (`ff0e50d3564f`) if the ring stops mid-write. Poll `CRR → 0` bounded (~200 ms); print
   the outcome (`CRR-after`, or a flagged `CRR STILL 1` timeout).
3. WHETHER `CRR` was 1 or already 0, program `CRCR = our_ring | RCS` — now that `CRR=0` the pointer
   field is actually loaded. If `init_pointers`' write already took (CRR was 0), this is an
   idempotent re-write. This leaves **NO window** where a command is issued on an un-re-seated ring.

**Falcon-safety argument (the invariant is absolute).** CA (Command Abort) is a command-ring
control op ONLY — it aborts the command ring and touches nothing else. The lever issues **no HCRST,
no CSB write, nothing that stops the Falcon service loop** (the class JB9f/JB9e proved fatal on this
firmware). The controller's own enumeration recovery (`abort_enum_command`, drivers/xhci/mod.rs)
already issues this exact CA handshake on this silicon, so CA is proven non-fatal here. The only
registers written are `CRCR` (op + 0x18) — the command-ring control register — never a Falcon /
CSB / reset register.

**M2 — event-ring re-seat ordering audit (no window; documented, no code).** The census showed the
firmware ERDP advancing per boot, raising the question of whether the controller could write back a
stale event to the FIRMWARE event ring after takeover. Traced ordering in `jb2b_attach`: JB9g halts
the controller (`RS=0`); THEN the unsafe block runs `init_interrupter` (ERSTBA/ERDP/ERSTSZ ← OUR
event ring), `init_pointers` (CRCR), `start()` (`RS=1`) — **all event-ring reprogramming happens
while the controller is halted (RS=0)**. A halted controller generates no events and performs no
event writeback; ERSTBA is freely writable (no CRR-style stop-gate). By the time `RS=1`, ERSTBA/ERDP
already point at our ring, so the controller never runs with the firmware's event ring. **No window
exists — the event-ring re-seat provably precedes the first RS=1.** No code change; if a future
reorder ever moved `RS=1` ahead of `init_interrupter`, closing the window would be its own flagged,
knob-gated change (not folded into M1).

**Knob-off** the quiesce + its call site vanish (byte-identical to baseline; zero `JBXC-CRCRQ`
strings; proven by two default `esp-jetson` builds hashing equal). Bench legs pre-registered in
`scripts/orin-xcarve-bench.md`.

**Bench pre-registration (the fork).** The decisive testbed is the historically-4/4-faulting leg-23
knobs (`UNAOS_SMPPROBE=23` era) PLUS `UNAOS_XCARVE_CRCRQ=1` (+ census `UNAOS_XCARVE=1` so the boot
documents itself). ⚠ **Disclosure:** adding the quiesce code CHANGES the image layout — the exact
4/4 leg-23 layout cannot be byte-preserved (this is the fourth distinct layout of those knobs; the
prior three sampled 4/4, ~50%, 0/4). The fault-rate comparison is therefore statistical; the
`JBXC-CRCRQ:` lines are the mechanism witness either way. Pre-registered outcomes (ordered by
PREDICTED likelihood after the review-lens correction above):
- **`CRR-before=0` every boot (THE PREDICTED RESULT)** ⇒ confirms on silicon what spec + census
  already say: the inherited ring was not running, init_pointers' CRCR write already took, the
  command-ring bucket CLOSES by observation. The re-seat still leaves no window; if the wall
  persists on other boots, the target is controller-internal beyond the command ring (final
  bucket).
- **quiesce lines + fault persists at JB9i** ⇒ same conclusion with the fault sampled in-window —
  command ring exonerated, controller-internal confirmed.
- **`CRR-before=1` + CA + clean boots ×3+** ⇒ would CONTRADICT §5.4.5 on this silicon (halted
  controller reading CRR=1) — treat as a silicon-erratum finding AND a strong FIXED signal;
  record exactly, both halves matter.

---

### ORIN-SMP-7 — the BOOT-STATE-CONTEXT bisect (`UNAOS_SMPPROBE=24..27`, knob-gated; bench Peter-attended)

§ORIN-SMP-6 + the XCARVE leg-23 close-out acquitted every code-shape suspect for the SMP-3 wall on
silicon — entry shape (leg 21), wake concurrency (leg 22), their conjunction (leg 23, replicated ×5).
What remains is BOOT-STATE CONTEXT: the original SMP-3 fault (IOB `SERR=0x12` / CBB-`0x6`, ADDR
`0x8000000000000200` — a bit-63 address, suggestive next to the XCARVE carveout wall's bit-63
`0x800000027767dc80`) fired from the real `UNAOS_TEGRASMP=1` kick-off at its production position,
while every surviving probe ran from the `smpprobe` dispatch point. This arc bisects WHERE in the boot
the wake happens — specifically, relative to the JB2b `jb2b_attach` xHCI takeover / JB9i
inherited-slot eviction (the XCARVE-suspect step, and the interplay the bit-63 echo suggests).

**The boot-ordering audit (the leg→position mapping, with code evidence).** In `tegra_early_stop`
(`main.rs`) the relevant order is: JB1c BPMP ungate + JB5/JB9f raw-handoff witnesses → JM4 (GIC-600 +
generic timer, `percpu::init(0)`) → global heap → **JB2b `jb2b_attach` xHCI takeover (incl. JB9i
eviction)** → the `smpprobe::run` dispatch (`main.rs`) → the `tegrasmp` `start_secondaries`
kick-off → JM6. Two facts fall out of that audit and shape the legs:

1. **The `smpprobe::run` dispatch (leg 23's site) and the `start_secondaries` kick-off are
   adjacent and BOTH post-xHCI-takeover** — nothing executable sits between them. So position is NOT
   what differed between leg 23 and the real SMP-3 run; and the code delta is also ~nil (leg 23's
   `run_real_entry_rapid` publishes via `smp_virt::probe_publish_real_path`, the line-for-line twin of
   `start_secondaries`'s pre-`CPU_ON` publication, then bursts the same `CPU_ON`s into the same
   real `_secondary_start_virt`; the only difference — a print-free burst vs SMP-3's print-per-call
   loop — was itself acquitted by legs 20/22). The residual enumerable delta reduces to the build
   FEATURE / image LAYOUT (`tegrasmp` vs `smpprobe`), which the XCARVE arc proved decides fabric
   exposure — the through-line to pursue.
2. **The one boot-state variable that is both in-lane and cleanly togglable is the wake's position
   relative to the xHCI takeover.** The earliest point at which the real-entry rapid wake can run
   (GIC + timer + SMC + serial all live, `percpu::init(0)` done) is immediately after JM4 + the heap,
   which is BEFORE `jb2b_attach`. So a second, PRE-takeover dispatch site (`smpprobe::run_pre_xhci`,
   placed right after `:: KERNEL HEAP ALLOCATED ::`) brackets the takeover against the existing
   post-takeover site, with ZERO `xusb_tegra.rs` touch.

**The legs (one variable per leg; pre-registered predictions; probe-only).** Legs 24 and 25 run the
IDENTICAL wake code (`run_real_entry_rapid`, the leg-23 real-entry × rapid 5-core path — publication
via the granted `probe_publish_real_path`, real `_secondary_start_virt`, `CORE_READY` online signal);
they differ ONLY in dispatch POSITION, so the pair isolates exactly one variable — the
takeover/eviction fabric state at wake time.

| knob | the ONE variable (position) | dispatch site | prediction |
|---|---|---|---|
| **24** | REAL entry × rapid 5-core at the **POST-xHCI-takeover** position (leg-23's site) — the REPRO CONTROL | `smpprobe::run`, after `jb2b_attach` | Per the boot-state hypothesis: FAULT (IOB `…0200`). Given leg 23's ×5 innocence at this exact position, the likely actual is **SURVIVE** — then the bisect INVERTS and the finding is the leg-24-vs-real-SMP-3 delta (audit point 1: image layout / build feature). |
| **25** | the SAME wake at the **PRE-xHCI-takeover** position — before `jb2b_attach`/JB9i eviction | `smpprobe::run_pre_xhci`, after JM4+heap | If leg 24 FAULTS and 25 SURVIVES → the takeover/eviction fabric state IS the trigger (the wall is created by the xHCI takeover, and a wake into the pre-takeover fabric is clean). If BOTH survive → the takeover-state axis is also acquitted; the residual is the build-layout delta (audit point 1), a non-probe follow-up. |

**Legs 26/27 — FOLDED (documented, not built).** Leg 26 ("wake immediately AFTER JB9i eviction, before
the rest of `jb2b_attach`") would need an instrumentation hook INSIDE `jb2b_attach` (`xusb_tegra.rs` —
another executor's file) → **OUT OF LANE, flagged to LC-orin**; and leg 24 (post-FULL-takeover) already
brackets the post-eviction fabric, so the coarse before/after bracket (25 vs 24) captures the
takeover-state question without it. Leg 27 ("full production post-wake path") is **DEGENERATE**: after
any probe leg returns, the BSP already proceeds to the JM6 EL1 drop + CAPSTONE with the woken APs parked
in WFI — exactly the real SMP-3 post-wake path (leg 23/24's APs run the real `__secondary_rust_virt` to
its WFI park). Both fold-reasons print a self-documenting line if 26/27 are ever armed; three legs (24,
25, and the acquitted-baseline leg 23 re-run) suffice. See `scripts/orin-smp7-bench.md`.

**Byte-identity note.** Knob-off, the whole `smpprobe` module and BOTH `main.rs` dispatch calls
(`run` and the new `run_pre_xhci`) are `#[cfg(feature = "smpprobe")]`-compiled-out; zero `SMPPROBE-7`
strings, `tegra:` count 109. The default tegra kernel's `.text` / `.rodata` / `.data` are BIT-identical
base-vs-HEAD; the loadable image differs by exactly **one byte** — a panic `Location` line-number
constant in `.data.rel.ro`, shifted by the new (compiled-out) `run_pre_xhci` dispatch site in `main.rs`
(the unavoidable source-line-number consequence of any new main.rs call site, cf. the SMP-3 kick-off
addition; no behavioral effect, running code unchanged). The armed images 24/25 are distinct kernels
carrying `SMPPROBE-7` strings; validate by ELF hash + `strings | grep SMPPROBE-7` + the live `sel=<n>`
on the first serial line.

**Gate (this executor).** `./arroyo check` green (both arches, knob-off) + `UNAOS_TEGRA=1
UNAOS_SMPPROBE=24/25` compile; `test-arm 22` MISSION SUCCESS; GICv3 `test-arm 40` CAPSTONE 6/6 + 3/3
secondaries (the shared `smp_virt.rs` path is byte-untouched — the arc only READS via the SMP-6-granted
`probe_publish_real_path`/`probe_core_online`); `kernel8-test` CAPSTONE COMPLETE (0 FAIL); x86 `test 25`
MISSION SUCCESS; knob-off `.text/.rodata/.data` bit-identical + the 1-byte `.data.rel.ro` note above; 2
armed leg tars + the knob-off DEFAULT staged. The metal verdict is the attended Orin bench with LC-orin
+ Peter (runbook `scripts/orin-smp7-bench.md`).

**⚡ CRCR+SMP-7 SITTING VERDICT (2026-07-16 attended, Peter + LC-orin; serial
`~/unaos-bench/jetson-serial-2026-07-16-crcr-smp7-sitting.log`; 6 boots / DC-cut recoveries;
media hash-verified on-stick per boot):**

- **CRCR probe (crcrq-leg23, 2 boots): `CRR-before=0` both boots — the predicted value — AND the
  boot FAULTED IN THE QUIESCE WINDOW BOTH TIMES, deterministically:** the fault (`…dc40`, same
  SNOC/ACI signature) landed exactly between the `CRR-before` print and the re-seat confirmation
  print, i.e. at the **CRCR write issued while RS=1** — the FIRST pre-JB9i fault ever observed,
  2/2 reproducible. **MECHANISM NAMED: engaging the command-ring machinery on the running
  inherited controller is the trigger** — a CRCR write (no command, no doorbell) suffices; the
  historical JB9i-time faults were the DOORBELL engaging the same machinery two steps later.
  Model: firmware leaves a controller-internal latch poisoned (or not) per boot; the first
  command-machinery engagement fires the FillWrite to the fixed address. **The quiesce lever is
  REFUTED as a fix in the strongest form — it fires the wall EARLIER.** Boot rule of thumb until
  fixed: do not write CRCR at RS=1 on the inherit path. The command-ring bucket is CLOSED
  (CRR-before=0 observed ×2); the target is controller-internal state engaged by command-ring
  operations. Next step (proposal, not spawned): firmware/NVIDIA-erratum investigation of the
  XUSB context-save/internal-latch behavior, and/or ordering levers that avoid RS=1 CRCR writes.
- **SMP-7 leg 24 (post-takeover control): SURVIVED** (5/5 real-path cores + CAPSTONE; first boot
  of the image was taken by the carveout wall pre-probe — retry cleared, wall data not SMP data).
- **SMP-7 leg 25 (PRE-takeover wake): SURVIVED** — 5/5 real-path cores online BEFORE
  `jb2b_attach` ever ran. **The position axis is exonerated end-to-end**; with legs 21-25 all
  innocent, **SMP-3's residual trigger = IMAGE LAYOUT** (the XCARVE through-line). Next
  experiment (proposal): relink the real `tegrasmp` image (the SMP-3 fault build) and re-bench.
  Bonus datum: the wall then took that same boot at JB9i with 5 secondaries online — signature
  unchanged (`…dc40`), the wall and live APs are independent.
- Wall fault-rate tally on the new-layout images this sitting: crcrq-leg23 2/2 (both in-window at
  the CRCR write), smpprobe24 1/2 (JB9i-time), smpprobe25 1/1 (JB9i-time, post-verdict).

**Post-sitting addendum (same evening):** the freshly-staged folded-default layout (`63e90f8`
knob-off) proved to be a WALL-FAULTER on metal — 2/2 boots RAS'd at JB9i (`…dc40`), presenting on
the panel as a "lockup" (the RAS power-off freezes the scanout). Wall data, not a regression: the
fourth-through-sixth new layouts built today have now ALL sampled the wall. Stick default
therefore restored to the metal-validated `cad623af…` (`d3ecf48` era, 20+ clean boots), verified
to shell on metal; the folded-default tar is flagged in the bench MANIFEST as a faulter, unfit
for stick-default duty. Standing rule until the wall is fixed: a stick DEFAULT must be a layout
with a clean multi-boot metal record — QEMU-green + fresh layout is not sufficient for the
default slot.

**⚡ NVIDIA-facing reproducer (R20, 2026-07-17, Peter's direct ask):** NVIDIA asked, on the
upstream forum report (topic 377113), for a way to reproduce this fault on their own bench.
`tools/orin-xhci-repro/` is a standalone `#![no_std]` UEFI Rust app (own Cargo workspace, no
UnaOS tooling required to build or run) that reads USBCMD/USBSTS/CONFIG/CRCR, confirms RS=1,
then — gated behind an operator keypress and a loud warning banner — issues exactly one
content-free echo write to CRCR (read the register, write the same value back), tracing the
exact trigger this sitting named above: a CRCR write while RS=1. Builds clean for
`aarch64-unknown-uefi`; QEMU cannot model the fault, so the actual reproduction is an
attended metal run, not exercised in this repo's CI. Draft forum reply:
`~/.claude/plans/unaos/review/unaos-orin-repro-REPLY.md` (Peter's call whether/when to post
and whether to offer the reproducer source). Landing checklist:
`~/.claude/plans/unaos/review/unaos-orin-repro-LANDING.md`. (Correction of record: the
"echo write" described above was the original design; the independent review lens changed the
one gated write to a synthetic, non-null, 64-byte-aligned pointer with RCS=1 —
`0x2_0000_0000 | 1` — matching the shape of the kernel's validated trigger write, since an
echo would load a NULL ring pointer per xHCI §5.4.5, an untested variant. `a412320`.)

**⚡ ATTENDED RESULT (2026-07-17, Peter, 26+ runs): NO REPRODUCTION.** The standalone
reproducer was run 26+ times across BOTH boot sticks (new official + old) and never fired the
fault. This is the pre-registered non-repro branch of the landing report, and it is a finding,
not a tool failure. Two hypotheses remain, unseparated:
1. **The bare CRCR write on the untouched UEFI-inherited controller is NOT the sufficient
   trigger** — the kernel's fuller takeover sequence (halt, reprogram DCBAAP/ERST/CONFIG,
   restart RS, THEN the quiesce write) does something necessary to reach the poisoned
   condition that a single direct register write does not.
2. **No boot in the window was poisoned** (the box-state-over-time axis) — the session had no
   positive control: a known wall-faulter kernel layout was not booted in the same window to
   confirm the box was in a faulting state at all. Precedent: the July-15 2/2-deterministic
   IOB faulter binary went 3/3 clean the next day unchanged.
Discriminating experiment (when a bench window opens): pair boots in ONE session — the known
wall-faulter layout vs. the reproducer, interleaved. Faulter fires + reproducer doesn't ⇒
hypothesis 1 confirmed (revise the reproducer toward the full takeover sequence). Neither
fires ⇒ hypothesis 2 (box not poisoned; result inconclusive, retry another day). **The
staged forum reply (`unaos-orin-repro-REPLY.md`) must NOT be posted as-is** — its reproducer
section describes a tool now known not to reproduce at n=26+; per the landing report's own
pre-registration, the reply's trigger framing needs revision first. The repo copy of the
tool's README was removed from the working tree (Peter, 2026-07-17) to avoid automated-scanner
friction; the tool itself stays cataloged here.

**⚡⚡ SAME-WINDOW DISCRIMINATION (2026-07-17 R21 attended sitting — the hypothesis-1 answer):**
serial of record `~/unaos-bench/jetson-serial-2026-07-17-r21-sitting.log`. The fresh merged-main
default candidate (`af1af39`, kernel `80475a57…`, tegra:109) went 2 clean boots (boot A fully
captured: CAPSTONE 6/6, zero RAS, **VUG-HONESTY parked-core witness PASS on silicon**; boot B
attested-unlogged) then **wall-faulted on boot 3** at USB enumeration — the exact carveout
signature (SNOC `0xec00030d`/SERR `0xd`/Carveout `0x3` + ACI FillWrite `0x9`, ADDR `…dc40`),
panel "lockup" = the RAS power-off freezing scanout. Candidate therefore **DISQUALIFIED for
default duty** (defaults rule); stick restored to validated `cad623af…` and the restore **proven
to shell** (third captured boot, CAPSTONE 6/6, clean). Then the decisive leg: **the standalone
reproducer ran 13-for-13 SILENT minutes after the kernel fault, same box, same window** (28
pre/post write lines on serial), on top of the morning's 26-run silence. **Verdict: hypothesis 1
CONFIRMED — the bare register write is NOT the sufficient trigger; the kernel's fuller takeover
sequence is required to reach the poisoned condition.** Hypothesis 2 (box not poisoned) is dead
for this window — the kernel path faulted minutes earlier. Consequences: (a) the NVIDIA reply
revision is UNBLOCKED with this framing (tool = honest negative + the takeover sequence as the
real trigger; Peter posts); (b) the wall remains live on current firmware; (c) the af1af39-era
layout joins the faulter ledger (~1-in-3 observed, small sample).

**⚡⚡ R21 CONSOLIDATED SITTING (2026-07-17 night; serial
`~/unaos-bench/jetson-serial-2026-07-17-r21b-sitting.log`; merged main `3338d55` media):**
- **ORIN-SMP-DEFAULT candidate (pure default build, kernel `922ab1ce…`): 1 fault / 2 clean.**
  Boot 1 fired the SMP-3-class IOB record (`0x…0200`, CBB `0x6` + ACI FillWrite) at the
  tegrasmp kick-off — the historical SMP-3 signature re-sampled by the new layout,
  probabilistic not deterministic here. Boots 2 and 3: **5/5 secondaries online on BOTH
  clusters, SGIs clean, VUG-HONESTY witness PASS, CAPSTONE COMPLETE, interactive shell — the
  first default-path 6-core UnaOS shells on Orin silicon.** Candidate NOT promoted (defaults
  rule: the record must be fault-free); stick default remains `cad623af…` (restored at close,
  content-verified). The SMP code itself is exonerated again — the kick-off fault is the
  known layout/box-state residual, now observed probabilistic on this layout.
- **RAST-TEGRA: FIRST 3D PIXELS ON THE ORIN PANEL** — witness build (kernel `b41989d0…`)
  rendered the cube on the real 1920×1200 inherited scanout: `90 frames in 91 ms — 989.010
  fps` (attended visual confirm: the animation completes in ~0.1 s and presents as a blue
  flash/square — frame PACING is a follow-up nit, the render itself is proven; contrast x86's
  21.9 fps per-pixel present). CAPSTONE COMPLETE same boot, zero faults.
- **ORIN-NET-1 census on real firmware: 8 Tegra234 PCIe controllers found and walked
  read-only** (controller 0 `pcie@140a0000` domain 8 status=okay with full
  appl/config/atu_dma/dbi/ecam reg map + ranges captured; controllers 1–7 enumerated; full
  detail in the serial log). The NET-2 scoping data now exists on the record; fold into
  §ORIN-NET-1's metal columns at the next docs pass on the merged tree.

#### XCARVE-SNOC FIX — the xHCI event ring + ERST leave image `.bss` for the heap (R23s1; shared-core, Peter-approved)

The diagnosis arc above and §VUG-RAS-LOCALIZER's VUG-RAS-ANALYZE verdict converged on one class: the
residual SNOC "Carveout Uncorrectable" FillWrite is a store into the **un-vetted kernel-image load
extent**, not an allocator miscomputation and not the NET rx path. This arc **pins and relocates the
writer**.

**Root cause (store-site evidence, not naive PA-match).** The xHCI **event ring** (`EventRing`, whose
`trbs: [Trb; 256]` array lived *inline* in the `static EVENT_RING`) and the **ERST** (`static mut
ERST_TABLE`) were the **only** xHC-DMA structures NOT heap-backed. Every other member of the DMA
surface — the command/transfer rings (`ring::allocate_ring`), DCBAA + scratchpad array/buffers
(`alloc_zeroed`), per-slot input/output contexts, HID buffers — is heap-allocated, so it lands in the
`HEAP-GUARD`-vetted, DMA-window-resident heap (boot-15's VUGRAS candidate table confirmed them all at
`0x2683c…`). The event ring + ERST sat instead in the **bootloader-chosen** image extent (boot-15:
`Allocated kernel at 0x25adea000`, 399 pages ⇒ `[0x25adea000, 0x25f79000)`), which `HEAP-GUARD` does
**not** vet for firewall carveouts. The CPU's construction store — `EventRing::new()` zero-fills 4 KiB
of TRBs at the static; `init_interrupter` writes the ERST entry — dirties cache lines whose PA the SNOC
firewall rejects, and the **FillWrite fires on writeback**, surfaced frames later by the VUGRAS
`DC CIVAC` churn (the H2 verdict: span A = the heap, which is carveout-clear, so the sweep *revealed*
the fault, did not cause it). The reported ADDR is **record-format** (bit-63 erratum, §JETSON-XCARVE
supersession) and reads near DRAM top (`0x800000026b900000 → 0x26b900000`), **NOT** the literal `.bss`
PA `~0x25e…`; do not root-cause by matching it. Two independent brackets localize the writer instead:
(1) the localizer's **timing bracket** — boot-15 faulted at `:: VUGRAS: idle tick 0 swept ::`,
immediately after the port-7 event was delivered/consumed; (2) the **structural inventory** — the
event ring + ERST are the sole `.bss`-resident xHC-DMA surface. (Boots 13 `0xbe000f80` and 14
`0x27724f340` are the same class on other boot paths.)

**Fix (no protection weakened — nothing mapped writable, RAS never masked).** Make the xHC DMA surface
**uniform**: every structure the controller reads/writes now lives in the vetted heap.
- `EventRing` holds a heap `*mut Trb` (via `ring::allocate_ring`, 64-byte aligned, zero-filled ⇒
  byte-identical initial state to the old inline `[Trb::new(); 256]`) — mirrors `TransferRing`.
- `init_interrupter` **heap-allocates the ERST** (`alloc_zeroed(Layout::new::<ErstTable>())`, 64-byte
  aligned per xHCI 6.5) and no longer takes an `erst_table_phys` argument; the `static mut ERST_TABLE`
  is deleted. The allocation is never freed (the controller is `'static`, same discipline as DCBAA).
- The formerly-**dead** `XhciController::event_ring_phys_base` field is now populated (it was only ever
  assigned `0` at construction — the phantom `event_ring_base=0x0` that sent the boot-15 investigation's
  lead #1 chasing an unset ring base), and the VUGRAS candidate dump gains an `erst_base=` field, so a
  capture witnesses **both** bases as heap-resident.

**Shared-core files touched (flagged — a shared xHCI change bites x86; verified below):**
`drivers/xhci/event.rs`, `drivers/xhci/mod.rs` (shared core); `arch/x86_64/pci.rs`,
`arch/aarch64/pci.rs`, `arch/aarch64/piusb.rs`, `arch/aarch64/xusb_tegra.rs` (the four `init_interrupter`
call sites drop the ERST argument).

**Gates (all green):** `./arroyo check` both arches + aarch64 `tegra,vugras,tegrasmp,xcarve_relink`;
`./arroyo test` **x86 MISSION SUCCESS** (`BOT + CSW`, the shared-xhci-bites-x86 precedent gate) with the
event ring + ERST now heap-backed; default `test-arm`, `UNAOS_GICV3=1 test-arm`, and
`UNAOS_GICV3=1 UNAOS_VUGRAS=1 test-arm` all **CAPSTONE COMPLETE** (localizer sweep runs, no regression);
`./arroyo kernel8` pi4 image builds (the `piusb.rs` path).

**Expected metal serial (`UNAOS_TEGRA=1`, the wall-repro boot):**
- `:: VUGRAS: xHCI DCBAA=0x2683… event_ring_base=0x2683… erst_base=0x2683… … ::` — event-ring and ERST
  bases now inside the heap `[heap_lo,heap_hi)`, **not** image `.bss` `~0x25e…`.
- a `vug` ×2 + shell-idle + VUGRAS burst run completes with **no `RAS Uncorrectable Error in SNOC …
  Carveout Uncorrectable`** and no ACI FillWrite through the xHC event path.

**Metal-owed:** QEMU cannot exercise the firewall (tegra is metal-only; the gates prove only no
regression + that the heap-backed rings enumerate). Re-run the boot-13/14/15 repro on the Orin
(default path, `UNAOS_VUGRAS=1`) and confirm the SNOC Carveout FillWrite no longer fires through a
`vug` ×2 + shell-idle + burst, with the VUGRAS candidate table showing the event ring + ERST
heap-resident.

### ORIN-SMP-8 — the tegrasmp RELINK (the layout-axis close-out; BUILD-ONLY, `UNAOS_TEGRASMP` + `UNAOS_XCARVE_RELINK`)

ORIN-SMP-7's attended sitting exonerated the wake POSITION axis end-to-end (legs 24/25 both put 5/5
real-path cores online, pre- and post-xHCI-takeover). With legs 21–25 all innocent on silicon —
entry shape (21), wake concurrency (22), their conjunction (23, replicated ×5), post-takeover
position (24), pre-takeover position (25) — **the SMP-3 discrimination space is EMPTY except one
axis: IMAGE LAYOUT.** That is the XCARVE through-line: the same knob-set rebuilt at three distinct
layouts sampled 4/4, ~50%, and 0/4 carveout-fault rates, with the fault ADDRESS itself moving with
layout (`…dc80` on old-layout images, `…dc40` on new-layout images). The only enumerable variable
left standing between the surviving leg images and the original `tegrasmp` image (which RAS-faulted
2/2 on 2026-07-15) is the build itself — feature set → image layout.

**The experiment (BUILD-ONLY — no new kernel surface).** The XCARVE relink pad
(`XCARVE_RELINK_PAD`, a `#[used]` 16 KiB inert `0xA5` static in its own `.xcarve_relink_pad` section,
`arch/aarch64/xusb_tegra.rs`) is composed onto the REAL `UNAOS_TEGRASMP=1` image — the exact SMP-3
kick-off (`smp_virt::start_secondaries`, the real 6-core Orin bring-up) at a shifted layout.
Both features imply `tegra`; `arroyo` composes `tegrasmp,tegra,xcarve_relink,tegra` and cargo
de-dups (compose verified: `./arroyo check` green both arches for `UNAOS_TEGRASMP=1` and
`UNAOS_TEGRASMP=1 UNAOS_XCARVE_RELINK=1`; feature-echo confirms both active). No code changed — the
pad and both features already exist from prior arcs; this arc is docs + runbook + staging only.

**Compose + layout evidence (`llvm-objdump -h`, tegrasmp-original vs tegrasmp-relinked; both built
this arc, the original is the bench control).** The pad shifts the whole image by exactly +0x4000
with zero semantic change (the takeover + SMP code is byte-for-byte identical):

| section | tegrasmp-original VMA | tegrasmp-relinked VMA | delta |
|---|---|---|---|
| `.rodata` | `0x3850` | `0x3850` | (unchanged — precedes the pad) |
| `.xcarve_relink_pad` | (absent) | `0x11e40` (size `0x4000`) | new, between `.rodata` and `.text` |
| `.text` | `0x2c000` | `0x30000` | +0x4000 (size `0x7addc` IDENTICAL — no veneer growth this build) |
| `.data.rel.ro` | `0xb6de0` | `0xbade0` | +0x4000 |
| `.data` | `0xca040` | `0xce040` | +0x4000 |
| `.bss` | `0xd1000` | `0xd5000` | +0x4000 |

Strings witnesses: both images carry the `AARCH64 SMP: ORIN-SMP-3` markers (11 each) and `tegra:`
count 109; zero `JBXC` strings (no census on either); `xcarve_relink_pad` section present only in the
relinked image. Both builds are deterministic (rebuild reproduced the ELF hashes exactly). ELF SHAs:
tegrasmp-original `510869fd…`, tegrasmp-relinked `095b9251…` (full SHAs in the bench MANIFEST).

**The two-signature discrimination (the crux of the sitting).** Two independent walls can take a
boot on these images; the runbook demands the operator read the RAS ADDR to tell them apart — only
one answers SMP-8:

| signature | RAS ADDR | class / register set | where it fires | means |
|---|---|---|---|---|
| **SMP-3 fault** (the axis under test) | ends `…0200` (`0x8000000000000200`) | IOB `SERR=0x12` / CBB-`0x6` | at `start_secondaries`, BEFORE the first `CPU_ON` result prints | the SMP-3 wall — the ONLY signature that answers this arc |
| **SNOC-Carveout / xHCI wall** (unrelated to SMP) | ends `…7767dcXX` (`…dc40`/`…dc80`) | SNOC `SERR=0xd` Illegal-address + Carveout `0x3`, ACI `SERR=0x4` FillWrite `0x9` | at the JB9i inherited-slot eviction (`DISABLE_SLOT 1..8 … drained`) | the xHCI-takeover carveout wall — WALL DATA, retry (may take any boot pre-probe) |

**Pre-registered predictions (verbatim in `scripts/orin-smp8-bench.md`, written BEFORE any boot).**
Boot A = tegrasmp-relinked ×2–3: a **clean boot to 5 real APs online** (`:: AARCH64 SMP: AP <n>
online … ::` ×5 + CAPSTONE 6/6, panel live) ⇒ **SMP-3 trigger = LAYOUT, CONFIRMED** — the production
6-core SMP path is CODE-COMPLETE and the SMP arc closes pending the carveout wall's real fix. A
`…0200` fault at the kick-off instead ⇒ **layout REFUTED for this image** — the first-ever refutation
of the layout axis (equally decisive: the SMP-3 trigger survives a +0x4000 relink, so it is not
purely layout — record exactly, re-open the residual, STOP and report). Boot B (optional) =
tegrasmp-original ×1: expect the historical SMP-3 fault (`…0200`) as the control that the wall still
reproduces at the original layout (a SURVIVE is also data — it would recast the 2026-07-15 2/2 as a
sample of a probabilistic layout-modulated wall, the XCARVE pattern). Either image may ALSO sample
the carveout wall (`…7767dcXX` at JB9i) pre-probe on any boot — wall data, retry.

**Staged media (three tars to `~/unaos-bench/flash/orin/`, MANIFEST re-hashed).**
`tegrasmp-relinked` (the layout-axis test image), `tegrasmp-original` (the 2026-07-15 fault-repro
control — flagged in the MANIFEST as EXPECTED to RAS at the SMP kick-off), and a `knoboff-default`
reference (byte-identity fallback — two default `esp-jetson` builds hash equal; **NOT a stick-default
candidate** per the ORIN-SMP-7-addendum standing rule: no clean multi-boot metal record, the stick
default stays `cad623af…`/`d3ecf48`). Gates green: `./arroyo check` both arches × {knob-off,
TEGRASMP, TEGRASMP+RELINK}; knob-off byte-identity re-proven; full `arroyo battery` GREEN (x86 `test
25` MISSION, arm virt v2 MISSION, GICv3 CAPSTONE 6/6 + 3/3 secondaries, `kernel8-test` 0-FAIL,
esp-jetson links); `UNAOS_HUBSTORAGE` x86 MISSION SUCCESS. Bench runbook: `scripts/orin-smp8-bench.md`.

**⚡⚡ SMP-8 SITTING VERDICT (2026-07-16 attended, Peter + LC-orin; serial
`~/unaos-bench/jetson-serial-2026-07-16-smp8-sitting.log`; 8 boots, 0 faults, both walls silent):**

- **Relinked tegrasmp (2/2 CLEAN): the production SMP path is CODE-COMPLETE on Orin silicon** —
  full boots to 5 real APs online + CAPSTONE 6/6 + live 6-core shell, twice.
- **Today-original-layout tegrasmp (1/1 clean):** the pre-registered fault prediction VIOLATED
  (STOP recorded) — but today's "original knobs" is itself a new layout at today's base.
- **THE TRUE CONTROL — the LITERAL July-15 2/2-faulting binary (`915249a6…`): 3/3 CLEAN today**,
  on the new stick ×2 AND the original shared stick ×1. **The layout axis is REFUTED as the
  sufficient explanation, and the stick/device axis is REFUTED too: the fault-determining state
  is BOX-STATE OVER TIME** (persistent firmware/fabric state that changed between 2026-07-15 and
  tonight — candidates: cumulative DC-cut history, firmware-internal latches; NOT image, NOT
  device, NOT code). This also retro-reads the carveout wall's "layout correlation": layout
  modulated the odds within a session, but the underlying poisoned-latch state is temporal.
- **SMP-3 CLOSES:** the fault was never the SMP code (legs 21–25 + tonight's 8 = every axis
  acquitted); the production 6-core bring-up runs end-to-end. The residual mystery (what box
  state loaded the dice on July-15) merges into the xHCI-wall/firmware-erratum investigation —
  one combined proposal to Peter, not two.
- Sitting-4 media provenance: relinked `095b9251…` / today-original `510869fd…` / July-15 binary
  `915249a6…` all hash-verified on-stick per boot; new official Orin stick commissioned mid-
  sitting (full ESP prep from staged tar; no more rMBP sharing). ⚠ Process note (cost one wasted
  boot): a mid-sitting "old stick" control ran on the NEW stick — caught by CONTENT-signature
  identity check (old stick carries HELLO.BIN/hello.txt), re-run correctly; media identity
  checks by content, not by operator memory, are now part of the flash discipline.
- **Bolt-1 attended window: SATISFIED, GREEN** (same evening, host-side): STATUS honest-AMBER →
  dry-run reviewed → attended `--apply` (SNAP-first) → all 5 mirrors coherent, penumbra 235/0/0,
  narino untouched. The reframed UnaFS-NATIVE vaire arc-2 proposal is UNBLOCKED (per the R18
  baton: UnaFS objects on the K-line machinery + NSSPAN-pattern per-phase ticks so the first
  native sync IS the baseline FS benchmark).

### ORIN-NET-1 — read-only PCIe root-complex + NIC recon (`UNAOS_PCIEPROBE`, knob-gated; census-before-touch)

Orin has no network path. The Jetson Orin Nano devkit's NIC sits behind the Tegra234 PCIe root
complex, so networking begins with knowing **exactly what the firmware (NVIDIA UEFI / L4T 39.2.0)
left us** at ExitBootServices — the SMP-2-style read-only census that scopes the real bring-up chain
(PCIe RC → NIC → smoltcp, already in-tree). This arc writes NOTHING to fabric or config space beyond
what reading requires: no BAR writes, no bus-master/command-register writes, no link retraining, no
power-domain state changes, and **no new page-table mapping** (a mapping is a write — the STOP
tripwire). The wall (JETSON-XCARVE) taught this track to census before it touches.

All code lives in `arch/aarch64/pcie_probe.rs` behind the `pcieprobe` cargo feature
(`UNAOS_PCIEPROBE=1`). The feature is **standalone** (it does NOT imply `tegra`, mirroring the
`smpprobe` pattern) so the same census can run on BOTH the metal tegra path and the QEMU `virt` GICv3
path — the metal build combines it with `UNAOS_TEGRA=1`. Knob-off, the module and its two call sites
vanish and every image (tegra AND virt) is **byte-identical to baseline** (verified: knob-off tegra
`esp-jetson` kernel ELF has zero `PCIE:` strings, `tegra:` count unchanged at 109, and the same-path
rebuild against base `45a06b2` hashes equal).

**Two layers, in strict order of trust.**

1. **DTB census (ALWAYS).** Walk the firmware's own device tree READ-ONLY (the same bounded
   big-endian token scan `fdt_tegra::Fdt`/`for_each_prop` already uses — a malformed blob degrades to
   a printed "not found", never a fault) and dump every `pcie@` controller: `compatible`,
   `device_type`, `status`, `reg`/`reg-names`, `ranges`, `interrupts`/`interrupt-map` (presence +
   size), `num-lanes`/`phy-names`, `power-domains`, `linux,pci-domain`. This alone names which
   controllers exist, which the firmware left **ENABLED** (`status = "okay"`), and — from the RC's
   `ranges`/child nodes — where the NIC lives. It is the deliverable's spine and is zero-MMIO-risk.

2. **Config-space liveness read (GATED, conservative).** ONLY for a controller the firmware left
   ENABLED (`status = "okay"`) AND whose config/appl aperture (`reg-names` = `"config"`, else
   `"dbi"`/`"appl"`) resolves **inside the already-mapped GiB-0 Device-nGnRE window** (`mmu_tegra`
   maps GiB 0 + RAM; it does NOT map the high Tegra234 PCIe config apertures). No new mapping is made.
   The read decodes vendor/device, class/subclass/prog-if/rev, header type, and BAR0..5 — all
   read-only, no config write. If the aperture is out of the mapped window (the expected Tegra234
   case — its `config` regions live high, e.g. the C-controller `0x2e…` range), the probe **records
   the blocker and leaves that controller un-walked**: NET-2 must map it Device-nGnRE first. A partial
   map with honest gaps beats a touched fabric.

**The poison-rejection rule (PI-V3D-1, cited in the probe's liveness comments).** PI-V3D-1's attended
Pi sitting found the V3D core block never decoded — every read returned the firmware's `0xdeadbeef`
fill — yet the probe's liveness gate FALSE-PASSED it (it treated the non-zero word as "present"). A
gate that only rejects zero is not a liveness gate. Here `is_poison()` rejects BOTH `0xffffffff` (the
PCIe master-abort / unclaimed-config return) AND `0xdeadbeef` (firmware fill): either is **ABSENT
DECODE, never "present"**. A live config space returns a plausible vendor id (not `0x0000`, not
`0xffff`) whose word is not a poison fill.

**Read-only invariant (the arc's review lens).** Every access is a `read_volatile` or a DTB byte
read — no `write_volatile`, no config/BAR/command write, no `SET_*` MRQ, no `CPU_ON`, no link
retrain. The DTB `status` is the enable oracle, gating the only MMIO the arc would ever touch to a
block the firmware itself declares enabled (the JX1 lesson: a gated Tegra block is an EL3-fatal touch,
unguardable — so we touch only `status = "okay"` apertures that are already mapped).

**Call sites (two, both `pcieprobe`-gated).**
- `tegra_early_stop` (main.rs), just after `:: KERNEL HEAP ALLOCATED ::` and before any JB2b xHCI work
  (the census is PCIe-only, independent of XUSB) — the **metal Orin census**.
- The virt GICv3 `is_v3()` block (main.rs), after `smp_virt::start_secondaries` and before the EL2→EL1
  drop — the **QEMU graceful-skip witness**.

**QEMU vs metal — the honesty boundary.** QEMU `virt` has no Tegra234 root complex (a generic
`pci-host-ecam-generic` at most), and on the GICv3 divergence path the UEFI handoff leaves
`boot_info.dtb_addr = 0`. So the census's only observable QEMU effect is the graceful-skip line, then
CAPSTONE completes unchanged:

```
:: PCIE: ORIN-NET-1 read-only PCIe/NIC census (DTB @0x0 size=0x0) ::
:: PCIE: no DTB handed off — census SKIPPED (graceful) ::
```

Everything past the DTB census (the config-space liveness read, the NIC identity/BAR/link-state map)
is **ATTENDED-METAL-PENDING**: the Orin devkit's live DTB is only present on real silicon. The census
is staged as a tar for an attended sitting (`scripts/orin-net1-bench.md`); the map's device columns
(which controller hosts the NIC, its vendor/device/class, link state as-left-by-firmware, the SCOPED
NET-2 chain) fill in from that boot.

**Gates green.** `./arroyo check` both arches × {knob-off, `PCIEPROBE`, `PCIEPROBE`+`TEGRA`}; knob-off
byte-identity re-proven (same-path rebuild vs base `45a06b2` hashes equal; zero `PCIE:` strings;
`tegra:` 109 unchanged); `test-arm 22` MISSION SUCCESS; `UNAOS_GICV3=1 test-arm 40` CAPSTONE 6/6 (both
knob-off AND knob-on — the knob-on run witnesses the graceful skip); `kernel8-test 35` 0-FAIL (29
PASS); `esp-jetson` links. Bench runbook: `scripts/orin-net1-bench.md`.

### ORIN-NET-2 — controller-0 link + device enumeration (`UNAOS_PCIE2`, knob-gated; the last recon before a driver)

NET-1's census named **controller 0** (`/bus@0/pcie@140a0000`, domain 8) firmware-ENABLED with a full
`appl|config|atu_dma|dbi|ecam` reg map, then read the downstream `config` window (`0x2a00_0000`) and got
`0xffffffff` — an ABSENT DECODE. NET-2 answers the two questions that scope the real driver arc (NET-3):
**is the link up, and WHAT DEVICE is behind it** (the NIC hypothesis). It is read-mostly recon: the ONLY
writes it performs are kernel page-table mappings; no fabric/config/BAR writes, no link retraining, no
BAR sizing, no device programming — with poison-rejecting liveness on every read.

All code extends `arch/aarch64/pcie_probe.rs` behind the `pcie2` cargo feature (`UNAOS_PCIE2=1`),
standalone (does NOT imply `tegra`, mirroring `pcieprobe`) so the recon runs on BOTH the metal tegra path
(`+UNAOS_TEGRA=1`) and the QEMU `virt` GICv3 witness. Two knob-gated call sites (`census2`) sit exactly
where NET-1's do: `tegra_early_stop` (metal, after the heap + MMU, before the JB2b xHCI work) and the
virt GICv3 block (witness). Knob-off, the module + both sites vanish (see the byte-identity note below).

**The NET-1 lesson corrected — read link state from DBI, not the downstream window.** On the DesignWare
Tegra234 root complex the downstream `config` window routes to the first downstream bus via the
controller's internal ATU and returns all-Fs when the link is down (or the CFG ATU region is unset) —
which is exactly what NET-1 saw. The **root port's own identity and link state do not live there**; they
live in the **`dbi`** aperture (`0x2a08_0000`), the RP's local config space, valid regardless of link
state. So NET-2 reads link state from DBI: it walks the RP capability list to the **PCIe capability**
(id `0x10`) and decodes **Link Status** — negotiated speed/width and the **Data-Link-Layer-Link-Active**
bit — the definitive "is the link up" answer, plus Link Capabilities (max speed/width) and the RP's
vendor/device/class/header-type. If DLL-active (link up), it then reads one level below (bus1:dev0:fn0
through the already-mapped `config` window), poison-rejecting, decoding vendor/device/class/header-type
and BAR0..5 **raw** (sizes reported UNKNOWN — the BAR-sizing write ritual is NET-3 territory).

**M1 — the Device-nGnRE MMIO mapper, and the PS-ceiling finding.** `mmu_tegra::map_mmio_window(pa, size)`
reaches an aperture for a read-only walk via the EXISTING kernel page-table path — the same L1-block
mechanism `map_fb_region` uses, but Device-nGnRE and idempotent against the already-mapped peripheral
windows, patching BOTH the live EL2 `L1` and the EL1-precise twin so the window survives a JM6 drop. It
returns `AlreadyMapped` / `Mapped` / `BeyondPsCeiling`. Applied to controller 0's apertures (metal reg
values from the r21b sitting):

| region | base | in GiB-0 device window? | reach |
|---|---|---|---|
| `appl` | `0x140a_0000` | yes | AlreadyMapped |
| `config` | `0x2a00_0000` | yes | AlreadyMapped |
| `atu_dma` | `0x2a04_0000` | yes | AlreadyMapped |
| `dbi` | `0x2a08_0000` | yes | AlreadyMapped |
| `ecam` | `0x2e_2000_0000` (Tegra234, 256 MiB) | **no — ~184 GiB** | **BeyondPsCeiling** |

The scoped NET-2 walk (RP link state via `dbi` + one level below via `config`) needs **no new mapping** —
all four low apertures fall inside the GiB-0 Device window `L1[0]` already maps. The **ECAM** whole-domain
enumeration window, and the MMIO `ranges` (`0x32_/0x35_…`, ~200–213 GiB), live **above the tegra regime's
36-bit PS output ceiling** (`TCR_EL2_VAL` PS = `0b001` = 64 GiB). A block descriptor there raises an
address-size fault, and reaching it needs a **TCR_EL2.PS widen to 40-bit** — a translation-regime change
**beyond a page-table write**. Per the arc's STOP tripwire, `map_mmio_window` **refuses** that (returns
`BeyondPsCeiling`, no descriptor written) and records it as the concrete NET-3 prerequisite rather than
performing it. So the mapper's writes-permitted budget is a ceiling, not a requirement: on controller 0
it installs **zero** new descriptors (low apertures already mapped, ECAM refused) — an honest, in-scope
outcome.

**The poison-rejection rule (PI-V3D-1)** carries over unchanged: `is_poison()` rejects both `0xffffffff`
and `0xdeadbeef` on every DBI/config read; an absent RP decode is a STOP-record (RAS-safe: no further
touch), never a false "present".

**Read-only invariant (the arc's review lens).** Every access is a `read_volatile` (DBI/config space) or
a DTB byte read; the only writes are the Device-nGnRE page-table descriptors `map_mmio_window` would
install (and on controller 0 it installs none). No config/BAR/command write, no `SET_*` MRQ, no link
retrain, no BAR sizing. Any RAS/SError, or any step that would need a write beyond kernel page tables
(the PS widen), is a STOP-record + leave-un-walked, not a workaround.

**QEMU vs metal — the honesty boundary.** On the `virt` GICv3 path the UEFI handoff leaves
`boot_info.dtb_addr = 0`, so `census2`'s only observable QEMU effect is the graceful-skip line, then
CAPSTONE completes unchanged (witnessed):

```
:: PCIE2: ORIN-NET-2 controller-0 link + device recon (DTB @0x0 size=0x0) ::
:: PCIE2: no DTB handed off — recon SKIPPED (graceful) ::
```

Everything past the DTB scope (the DBI link-status read, the RP identity, the device below) is
**ATTENDED-METAL-PENDING** — controller 0's live registers exist only on real Orin silicon, and NET-1's
metal evidence (`config` = all-Fs) strongly predicts the link is **DOWN** as-left-by-firmware, i.e. the
expected metal verdict is "link down, RP = ⟨vendor/device⟩, no device enumerable below." The recon is
staged as a tar for an attended sitting (`scripts/orin-net2-bench.md`).

**The NET-3 scope this implies.** (1) **Widen the tegra translation regime's PS to 40-bit** so the ECAM
(`0x2e_2000_0000`) and the MMIO `ranges` (~200 GiB) become mappable — the prerequisite for any
multi-bus enumeration or BAR assignment. (2) If the link is down, **bring it up / retrain** (appl + PHY
programming, LTSSM) — the first *write* to the fabric, which this read-only arc does not do. (3) Then
enumerate, size BARs, and bind a driver.

**Byte-identity (knob-off) — the ratified 1-byte Location class, objcopy-verified + disclosed.** Knob-off
the `pcie2` module + both call sites are compiled out, but the two gated `#[cfg]` blocks in `main.rs`
occupy source lines, shifting the `#[track_caller]` Location line number of the `jb2b_attach` call below
them by +24 (the count of inserted lines). Verified per-section against baseline `922ab1ce` (knob-off
`esp-jetson kernel.elf`): `.text`, `.rodata`, `.data`, `.got` are **byte-identical**; `.data.rel.ro`
differs by **exactly one byte** — a single `core::panic::Location` `line` field, `1378 → 1402`
(low byte `0x62 → 0x7a`). The rest of the ELF delta is non-loaded DWARF line info. The **loadable,
executable image is unchanged** but for that one Location literal; `tegra:` count 109, zero `PCIE2`
strings knob-off.

**Gates green.** `./arroyo check` both arches × {knob-off, `PCIE2`, `PCIE2`+`TEGRA`} (zero net-new
warnings on every combo); `test-arm 22` MISSION SUCCESS; `UNAOS_GICV3=1 test-arm 40` CAPSTONE 6/6 + 3/3
secondaries + idle/busy heartbeat + VUG-HONESTY PASS (both knob-off AND `PCIE2`-on — the knob-on run
witnesses the graceful skip); `kernel8-test` 0-FAIL; `esp-jetson` (+`UNAOS_PCIE2=1`) links. Bench
runbook: `scripts/orin-net2-bench.md`.

### ORIN-NET-3 — PS widen + controller-0 link bring-up + device enumeration (`UNAOS_PCIE3`, knob-gated; the lane's first fabric writes)

NET-2 named the exact blockers: controller-0's ECAM (`0x2e_2000_0000`, ~184 GiB) and MMIO `ranges`
(~200–212 GiB) sit **above** the tegra regime's 36-bit PS output ceiling, and the link is expected DOWN
as firmware leaves it. NET-3 removes the ceiling, brings the link up, and identifies what is behind it —
the last step before a NIC driver arc. It is the lane's **first deliberate fabric-write arc**, and it
performs writes in **exactly three classes**, each announced on serial *before* it is issued:

| # | write class | where | what |
|---|---|---|---|
| M1 | **TCR PS/IPS widen 36→40-bit** | `mmu_tegra` (EL2 + EL1 fallback) + `boot_tegra` (post-drop EL1) | one system-register field (PS `0b001→0b010`) programmed at MMU-enable, knob-gated; lets `map_mmio_window` reach the ECAM |
| M2 | **appl LTSSM enable** | controller 0 `appl` block, `APPL_CTRL` bit 7 | one read-modify-write to set `LTSSM_EN`, then poll DLL-active (finite backstop) |
| M3 | **BAR sizing ritual** | the enumerated device's BARs (via ECAM) | per BAR: all-ones probe → readback → **restore original immediately** |

Everything else stays read-only: **no** driver bind, **no** bus-master/MEM decode enable, **no** MSI, **no**
DMA, **no** writes to any other controller, **no** PERST/PHY reprogramming beyond the LTSSM enable. Recon
stops at "device identified, BARs sized, link state recorded." Poison-rejection (PI-V3D-1) guards every
identity read. Any RAS/SError raised by a write lands in the `mmu_tegra` Part-C / healed `exceptions.rs`
vectors (recorded syndrome + spin) — that IS the STOP-record for an unexpected fabric fault. All code is
behind the `pcie3` cargo feature (`UNAOS_PCIE3=1`), which **implies `pcie2`** (it builds on NET-2's
`census2` / `map_mmio_window` machinery); the metal M2/M3 writes are additionally `tegra`-gated.

**M1 — the PS widen, and the two ceilings.** The tegra regime maps PA via 1 GiB L1 blocks. NET-2's
`TCR_EL2` PS field was `0b001` = 36-bit = **64 GiB output ceiling**, so a block descriptor for the ECAM
(~184 GiB output) raised an address-size fault and `map_mmio_window` **refused** it (`BeyondPsCeiling`).
NET-3 widens PS to `0b010` = 40-bit = **1 TiB output ceiling** (`TCR_EL2_ACTIVE` / `TCR_EL1_ACTIVE`,
knob-gated), so the MMU may *emit* the 38-bit output addresses. Crucially the widen flips **only the
output field, not `T0SZ`** — the L1 table still spans **512 GiB** (512 entries × 1 GiB, 39-bit VA), and
that is enough VA to identity-map every controller-0 aperture (max ~212 GiB). So after the widen there are
**two** reachability limits, and `map_mmio_window` enforces both:

- **PS output ceiling** — `PS_OUTPUT_CEILING_GIB` (64 knob-off, **1024** under `pcie3`).
- **L1 table VA extent** — `L1_GIB_EXTENT = 512` (the array-safety guard: `l1.add(gi)` is only in
  bounds for `gi < 512`, regardless of the wider PS ceiling).

The tighter of the two binds: after the widen it is the **512-GiB table extent**, comfortably above every
controller-0 aperture. The audit of the old 64-GiB constant (`grep PS_GIB_CEILING`) confirmed the only
MMIO-ceiling site was `map_mmio_window`; the remaining `< 64` bounds (`build_l1`'s `ram_gib_mask`,
`map_fb_region`'s DRAM bound, `gib_mapped`) are RAM/framebuffer data-structure widths (Orin RAM/scanout ≤
~10 GiB), independent of the MMIO output ceiling — deliberately unchanged.

Applied to controller 0 under `pcie3`:

| region | base | NET-2 reach (36-bit) | NET-3 reach (40-bit) |
|---|---|---|---|
| `appl` / `config` / `dbi` | `0x140a_0000` / `0x2a00_0000` / `0x2a08_0000` | AlreadyMapped (GiB-0) | AlreadyMapped |
| `ecam` | `0x2e_2000_0000` (256 MiB, ~184 GiB) | **BeyondPsCeiling** | **Mapped** (new Device-nGnRE block) |

**M2 — link bring-up (controller 0 only).** With the link left down by firmware, NET-3 runs the `appl`
LTSSM-enable sequence — **Linux `drivers/pci/controller/dwc/pcie-tegra194.c` is the documentation of
record**. The single write sets `APPL_CTRL.LTSSM_EN` (bit 7); we then poll **DLL-active** via the RP's DBI
PCIe-capability Link Status (the NET-2 read path) *and* the appl-side `APPL_LINK_STATUS.RDLH_LINK_UP`
mirror, with a bounded spin backstop, and record the `APPL_DEBUG` LTSSM state (`0x11` = L0) either way. A
still-down link after a correct enable is an **honest hardware result** — recorded, not improvised;
further bring-up (PERST deassert / PHY retrain) is beyond the M2 enable sequence and this arc's three write
classes.

**M3 — enumerate + BAR sizing.** With the link up, NET-3 enumerates the downstream device through the
**now-mapped ECAM** (`ecam_base + (1<<20)` = bus1:dev0:fn0 — the direct hardware config window M1
unlocked, so **no iATU CFG-region fabric write** is needed, the blocker NET-2 flagged), poison-rejecting
the identity read. It then runs the standard **all-ones/readback BAR-sizing ritual** on that device's
BARs — writing `0xffffffff`, reading the size mask, and **restoring the original immediately** — handling
32- and 64-bit memory BARs, per-BAR write announced. No decode-enable, no driver bind.

**QEMU vs metal — the honesty boundary.** QEMU `virt` models **no Tegra234 RC**, so — exactly as NET-2 —
all link/device answers are **attended-metal**. The tegra TCR widen is only programmed on the metal boot;
QEMU's gates are two: (1) `census2`'s **graceful skip** (`dtb_addr = 0` on the GICv3 handoff), and (2) a
dedicated **PS-widen mapping witness** (`ps_widen_witness`, on the GICv3 virt path) that exercises the real
`map_mmio_window` reach ceiling and **inverts NET-2's regression** — the ECAM that NET-2 refused is now
reachable, and refusal persists above the reachable range:

```
:: PCIE3: ORIN-NET-3 PS-widen mapping witness (QEMU virt; the tegra TCR widen itself is metal-only) ::
:: PCIE3:   ECAM 0x2e20000000 (+0x10000000, GiB 184): REACHABLE (NET-2 BeyondPsCeiling refusal INVERTED by the 40-bit widen) ::
:: PCIE3:   refusal preserved: @512GiB(table-extent)=true @1TiB(>40-bit)=true ::
:: PCIE3: ORIN-NET-3 PS-widen witness: PASS ::
```

On `virt` the `mmu_tegra` L1 statics are **not** the active regime (the boot core translates through
`boot_virt`'s table), so the descriptor the witness writes into the inert static is functionally invisible
— it observes only the returned reach classification. Everything past that (the appl LTSSM enable, the
downstream device identity, the BAR sizes) is **ATTENDED-METAL-PENDING**; the recon is staged as a tar for
a consolidated sitting (`scripts/orin-net3-bench.md`).

**The fabric-write ledger (every deliberate write this arc adds).** (M1) `TCR_EL2`/`TCR_EL1` PS/IPS
`0b001→0b010` at MMU-enable (system-register, knob-gated) + the Device-nGnRE **page-table descriptor** for
the ECAM GiB that `map_mmio_window` now installs. (M2) one `APPL_CTRL |= LTSSM_EN` read-modify-write on
controller 0. (M3) per enumerated BAR, an all-ones probe write **and** an immediate restore write (≤ 2 per
32-bit BAR, ≤ 4 for a 64-bit pair). That is the complete set; nothing else touches fabric, config, or
system registers.

**⚠ CENSUS2LIE — the verdict line lied *in the capture*, and the captures keep it (orin 11, 2026-08-31).**
`census2` prints its terminal verdict **after** `net2_link_and_device` returns, and that verdict read
`ORIN-NET-2 controller-0 recon DONE (read-only; page-table mappings the only writes)` on **every** build,
`pcie3` included. From `893fe5c7` onward the string was false the instant it reached the wire: the pass
directly above it had already enabled an LTSSM and driven all-ones probes into BAR dwords. This is worse
than the stale header comments the sibling PCIEHDR pass struck — a comment misleads a reader of the
source; a printed verdict misleads the **capture**, which is the evidence this project adjudicates on.
Staged media `boot7h`, `boot7i` and `boot7j` (all `net4`, hence `pcie3,pcie2` — see
`~/unaos-bench/flash/orin/MANIFEST`) each carry it, and **those logs are never edited**. So, for the
record: when reading any Orin capture taken before this correction, **the read-only claim on that line is
void**, and the `>>> FABRIC WRITE` lines are the only truthful account of what that boot wrote.

The correction is forward-only and **line-neutral** — a `#[cfg]` split occupying the same four source
lines, so the knob-off `Location` ledger disclosed below is undisturbed. Under
`not(all(pcie3, tegra))` the literal is unchanged byte for byte (there, the page-table descriptors really
are the only writes, and `scripts/orin-net2-bench.md`'s wire block stays correct as written). Under
`pcie3 + tegra` the line now states the pass is **not** read-only, names the two fabric-write classes it
arms, and keeps the bounding that is genuinely true — controller 0 only, nothing outside those classes, no
driver bind. Two deliberate properties of the new wording: (1) neither write is unconditional at runtime
(the LTSSM enable is skipped when firmware already left the link up — exactly what the metal sitting's
`LINK-UP-pre-LTSSM` observation recorded — and the BAR probes need a device answering), so the line
advertises what the image **arms** and refers the reader to the `>>> FABRIC WRITE` lines for what a given
boot **issued**; (2) it says explicitly that a `net4` image's `COMMAND` decode-enable happens *below* this
line, so the bounding cannot be misread as a claim about the whole boot. What may **not** be concluded
from the new line, and could be from the old one, is that this pass cannot bring a link up. It can, and
that is its purpose.

**Byte-identity (knob-off) — the ratified 1-byte Location class.** Knob-off (`pcie3` and `pcie2` both off)
the module blocks + all call sites are compiled out. The `TCR_*_ACTIVE` constants fold to the exact NET-2
literals (so `enable_el2`/`enable_el1`/the drop program identical values and the `mmu-regs` banner is
unchanged), and the added `#[cfg]` source lines shift the `#[track_caller]` Location `line` field of the
`jb2b_attach` call below them — the same ratified 1-byte class NET-1/NET-2 disclosed. Verified per-section
against baseline `3fe218a` (knob-off `esp-jetson kernel.elf`): **`.text` (538896 B), `.rodata`, `.data`,
`.got` byte-identical**; **`.data.rel.ro` differs by exactly one byte** — a single `core::panic::Location`
`line` low byte `0x7a → 0x87` (the `#[cfg(pcie3)]`/comment lines added before the `jb2b_attach` site shift
its `#[track_caller]` line number). The loadable image is unchanged but for that one Location literal.

**Gates green.** `./arroyo check` both arches × {knob-off, `PCIE3`, `PCIE3`+`TEGRA`} (zero net-new
warnings on every combo); `test-arm 22` MISSION SUCCESS; `UNAOS_GICV3=1 test-arm 40` CAPSTONE 6/6 +
VUG-HONESTY PASS (knob-off **and** `PCIE3`-on — the on run witnesses the census2 graceful skip **and** the
PS-widen witness PASS); `kernel8-test` 0-FAIL. Bench runbook: `scripts/orin-net3-bench.md`.

### ORIN-NET-4 — RTL8168/8111 GbE driver + smoltcp bind (`UNAOS_NET4`, knob-gated; the Orin's first network path)

**The metal facts NET-4 stands on (the NET-1/2/3 recon ground truth, not re-litigated).** The consolidated
NET-3 sitting resolved the two questions the recon existed to answer, and they are **load-bearing** for the
driver:

- **The device is a Realtek RTL8168/8111 GbE controller** — `vendor 0x10ec`, `device 0x8168`, at
  controller-0 bus1:dev0:fn0 (reached through the PS-widened ECAM). This fixes the *programming model*:
  the datasheet-standard **C+ command / descriptor-ring** interface (Realtek + Linux `r8169`).
- **The link was observed UP (gen1 x1) — the `LINK-UP-pre-LTSSM` observation.** The RP's DBI PCIe-capability
  Link Status read DLL-active before the M2 `APPL_CTRL.LTSSM_EN` write even landed (firmware left the link
  trained), so a device answered below the root port and the ECAM enumeration succeeded. NET-4 therefore
  does not re-fight link bring-up (NET-3 owns that); it *claims the device NET-3 found*.
- **The BARs sized:** BAR0 I/O `0x100`, **BAR2 mem `0x1000`** (the 4 KiB register window — the driver's
  MMIO), BAR4 mem `0x4000` (MSI-X). NET-4 drives **BAR2**.

**What NET-4 is.** The Orin's first *network path*: the driver that turns "device identified" into "packets
move." It builds directly on NET-3 (`net4` **implies `pcie3`**) and runs on the metal Orin **after** the
NET-3 `census2` has widened the regime, enabled the LTSSM, and enumerated bus1:dev0:fn0. In one bring-up it:

| step | what |
|---|---|
| **claim** | resolve controller-0's `ecam` from the live DTB (tegra-RC + firmware-`okay` gated), map it via the PS-widened `map_mmio_window`, read bus1:dev0:fn0, poison-reject the identity, and **confirm it is the RTL8168** (`0x10ec:0x8168`) before touching anything |
| **decode-enable** | set the device's `COMMAND` register **MEM-space + bus-master** — the config write NET-3 deliberately *refused* (a driver's job), so the BARs decode and the NIC can master DMA |
| **BAR map** | resolve BAR2 (64-bit-BAR aware) and map its 4 KiB register window Device-nGnRE via the same PS-widened path |
| **reset + MAC** | soft-reset the MAC (`CR.RST`, finite backstop), read the station MAC from `IDR0..5` |
| **rings** | allocate the C+ **RX (32) / TX (8) descriptor rings** + DMA buffers, program `RDSAR`/`TNPDS`, `RMS`/`MTPS`/`TCR`/`RCR`, enable `CR = RxEnb\|TxEnb` (RTL8168 programming-guide / `r8169` `rtl_hw_start` order) |
| **bind** | build a **smoltcp 0.13 `phy::Device`** over the rings (the x86 e1000/`smolnet` seam, now literally shared) + an `Interface` (MAC, static bring-up CIDR, default route) and poll it. The `phy::Device`/`RxToken`/`TxToken` boilerplate is the **shared `crate::net_phy`** adapter (`SmoltcpPhy<N, O>` over the small `RawNic` trait — `transmit`/`rx_frame_raw`/`mac`); NET-4 implements `RawNic` for its `NET4_DEVICE` registry. See **§NET-PHY**. |

**DMA / identity-map invariant (and its one metal risk).** `mmu_tegra` builds an **identity map (VA==PA)**
for RAM, so — exactly as the x86 e1000 relies on UEFI's 1:1 tables — a heap allocation's virtual pointer
*is* the physical address the NIC DMAs against. The rings are `alloc_zeroed` (256-byte-aligned bases), the
pointer used verbatim as the descriptor/buffer physical address. The one unknown QEMU cannot settle:
whether the **SMMU** (`smmu_tegra`) is translating or bypassing controller-0's PCIe stream IDs. NET-4
programs the identity-physical addresses and documents the SMMU-bypass assumption; an attended sitting
confirms it. This is why the arc is **code-complete-prior-to-metal by design**. The **second** unknown
(review-lens fold): **cache coherency** — rings/buffers are Normal cacheable RAM handed over with
`dsb sy` only (ordering, not clean/invalidate); correctness assumes Tegra234 controller-0 PCIe is
I/O-coherent toward DRAM. Metal signature if it isn't: rings never advance / torn or zero frames on a
live link; the fix is clean-before-OWN + invalidate-before-read, never a weakened OWN protocol.

**Poison-honesty (the PI-V3D-1 lane law) throughout.** The device-identity read rejects `0xffffffff` /
`0xdeadbeef` as absent decode; the ring init does a **poison-honest `TCR` readback** and *fails the
bring-up* (rather than trusting a dead controller) if the register space returns open-bus.

**Write discipline.** NET-4, being a driver, does the writes NET-3 refused — the `COMMAND` decode-enable and
the RTL8168 control/ring register program — each **announced on serial before issue**. It touches only
controller-0's downstream device and that device's own BAR2: no other controller, no MSI/MSI-X, no PERST/PHY.

**QEMU vs metal — the honesty boundary.** QEMU `virt` models **no Tegra234 RC**, so the whole MMIO/DMA +
smoltcp layer is additionally **`tegra`-gated**. A `net4`-standalone (virt) build prints **one honest
witness line** and returns before any MMIO — the GICv3 regression run is unperturbed:

```
:: PCIE4: ORIN-NET-4 RTL8168 driver compiled; no Tegra234 RC on this build (QEMU virt) — bring-up is metal-only (UNAOS_NET4=1 UNAOS_TEGRA=1) ::
```

On metal (`UNAOS_NET4=1 UNAOS_TEGRA=1`) the full claim → rings → bind sequence runs; live ICMP/ARP over the
bound interface is **attended-metal** (the devkit link has no DHCP lease pre-config, so a static bring-up
address lets the interface bind and exercise ARP once the link's real subnet is known).

**Byte-identity (knob-off).** `net4` is default-OFF and armed only by `UNAOS_NET4=1`; with it off the module
+ both call sites are compiled out **and the smoltcp dep is not pulled** (it is declared optional under
`net4`), so the default tegra/virt media are byte-identical to baseline. `net4` is *not* stripped by
`arm_features` (unlike the x86-only `smolnet`) — it is a real aarch64 feature.

**Gates green (pre-metal).** `UNAOS_NET4=1 UNAOS_TEGRA=1 ./arroyo check` both arches (zero net-new
warnings), `net4`/virt + default-off both arches; `test-arm 22` MISSION SUCCESS; `UNAOS_GICV3=1 test-arm 40`
CAPSTONE 6/6 + VUG-HONESTY PASS (knob-off **and** `net4`-on — the on run fires the `PCIE4` witness line and
still completes CAPSTONE 6/6, i.e. the net4 virt build does not perturb the GICv3 run). Metal verification is
deferred to an attended sitting. Bench runbook: `scripts/orin-net4-bench.md`.

### ORIN-NET-4b — the outbound-iATU fix-forward (FAULT-AT-M1: raw PCIe BAR deref'd as a CPU address)

**The fault of record (verbatim brief; the silicon record, NOT re-litigated).** The NET-4 driver reached
the RTL8168 (config reads/writes via ECAM fine, the NET-3 recon preamble twice-confirmed), then the
**FIRST BAR-register write** (CR soft reset at the BAR2-mapped address) raised a **RAS Uncorrectable** —
SNOC *"Illegal address (software fault)"* / Carveout, ADDR body `a5a5a5a5a5a5` poison fill; recovery needed
a **DC cut**. Bench observation to adjudicate: **BAR2 read back `0x4000_4000`** — a PCIe BUS address; with
the iATU unprogrammed there is no outbound CPU→PCIe MEM translation, and the driver mapped the raw BAR value
as a CPU physical address and dereferenced it.

**Adjudication — the bench observation was RIGHT.** Firmware assigns the device's BARs inside controller-0's
PCIe MEM window (PCI base `0x4000_0000`), so `0x4000_4000` is a *PCIe bus* address. The old path
(`bar_base = bar2 & !0xf`) treated it as a CPU PA and called `map_mmio_window(0x4000_4000, …)`. `0x4000_4000`
falls in **GiB 1** — the SYSRAM/BPMP carveout window `mmu_tegra::fill_table` maps Device-nGnRE — so
`map_mmio_window` even returned `AlreadyMapped` without complaint. The first register write
(`0x4000_4000 + CR`) then hit a protected Tegra carveout → the SNOC illegal-address RAS fault + `a5a5…`
poison. The shape fully explains the fault; nothing else needed.

**The ATU design (DWC / `pcie-tegra194` sequence-of-record).** The DesignWare host model reaches a PCIe MEM
address from the CPU through an **outbound iATU region**: the DT `ranges` property gives the CPU
aperture ↔ PCIe-address windows, and each outbound region maps `[cpu_base, cpu_base+size) → PCIe target`.
The fix:

1. **Resolve** controller-0's `ranges` from the live DTB and pick the MEM window (space code 2/3) whose
   `[pci_base, pci_base+size)` **contains** the firmware BAR2 value; resolve the `atu_dma` reg region as the
   ATU base (DWC-core `dbi + 0x30_0000` fallback documented).
2. **Program** DWC outbound iATU **region 0** for that whole window (unrolled registers at
   `atu_base + N*0x200`: LOWER/UPPER BASE, LIMIT, TARGET, CTRL1 = TYPE_MEM, CTRL2 =
   `ENABLE|INCREASE_REGION_SIZE`) — every write announced before issue, region enabled last.
3. **Translate, do not reassign.** Keep firmware's BAR assignment (it already sits inside the
   ranges-described window NET-3 sized it in) and compute the **CPU-side aperture** address
   `cpu_addr = cpu_base + (bar_pci − pci_base)` (~200 GiB up, inside the PS-widened 40-bit / 512-GiB-table
   reach). Map **that** Device-nGnRE and drive the registers there — never the raw BAR value. Reassigning
   the BAR would mean more fabric writes for no gain and diverge from the Linux DWC model (which programs
   outbound ATU from `ranges` and leaves enumerated BARs in place). **Choice: keep + translate.**

**Why reads through the CPU aperture are safe where the raw BAR was fatal.** `cpu_addr` targets the RC's own
outbound MEM aperture (RC-owned MMIO); a mistranslation or a down link returns **UR / all-ones**, never a
carveout. The raw BAR value aliased DRAM/SYSRAM — a *write* there is fatal. So the fix both (a) routes
accesses through the aperture and (b) earns a pre-write probe.

**The M2/M3 guard — poison-honest readback before the first write (V3D-2 lesson, made law).** After mapping
the CPU aperture and **before any register write**, the driver reads **TCR** (`0x40`, whose chip-version bits
a live RTL8168 always returns — `r8169` reads exactly this to identify the MAC) and rejects the poison fills
— open-bus `0xffffffff`, firmware `0xdeadbeef`, and now the **carveout `0xa5a5a5a5`** the M1 fault left
(added to `is_poison`). A poison readback ⇒ the register window is not live ⇒ the bring-up is **REFUSED**
cleanly, before any write, so the first-write fault can never recur. This guard is the general rule for the
driver flow: **every new MMIO window earns a probe read before its first write.**

**Write discipline unchanged, plus the ATU class.** The iATU writes target the controller's own internal
register block (GiB-0 device window, always decoding on a powered RC — NET-2/3 read `dbi`/`appl`/`ecam`
there), not a carveout, so they carry none of the M1 fault's risk. Each is announced `>>> ATU WRITE
(M1-fix): …`. The COMMAND decode-enable and RTL8168 control/ring program are unchanged.

**Gates green (pre-metal; QEMU models no Tegra234 RC, so the metal path is unexercised by construction).**
`./arroyo check` default + `UNAOS_NET4=1 UNAOS_TEGRA=1` + `UNAOS_VNET=1` both arches (zero net-new
warnings); `UNAOS_GICV3=1 test-arm 40` CAPSTONE 6/6; `UNAOS_NET4=1 UNAOS_GICV3=1 test-arm 40` `PCIE4`
witness + CAPSTONE 6/6; `test-arm 22` MISSION SUCCESS; `test 22` unregressed; `kernel8-test` 0 FAIL. Metal
verification (the real first-write, now guarded) is the next attended sitting. Bench:
`scripts/orin-net4-bench.md`.

### ORIN-SMP idle-heartbeat — the parked-core pinned-bar fix (per-core telemetry honesty)

> Numbering note: the spawning round labelled this arc "SMP-6", but SMP-6/7/8 are already merged
> (SMP-8 closed the SMP-3 bring-up mystery — the production 6-core path is code-complete). By the
> real sequence this is the SMP-**9** step: bring-up is done, so the next in-lane SMP work is making
> the now-complete multi-core telemetry honest. Filed under the spawn's label for continuity.

**The gap.** The VUG-1 CPU-pulse meter reads `sched::meter_cpu_ticks(cpu) -> (CPU_BUSY, CPU_IDLE)`
and shows `busy/(busy+idle)` per core. Those counters are bumped **only inside `dispatch_next`**
(idle on an empty run queue, busy on a dispatch). A secondary brought up on the GICv3 path
(`smp_virt::__secondary_rust_virt`) comes online, publishes `CORE_READY`, then **parks in a bare
`loop { wfi }`** — it never enters `sched::run()`, so it never calls `dispatch_next`, so its
`(CPU_BUSY, CPU_IDLE)` stay `(0, 0)` forever. `(0,0)` renders a **pinned/undefined** meter bar for a
demonstrably-online-idle core: online-idle is indistinguishable from wedged/never-ran. This is the
follow-up flagged at the SMP-6 vug metal witness (*"parked cores' bars read PINNED"*).

**The fix (additive, in-lane).** `sched::note_core_idle(cpu)` — a bounds-checked, lock-free-relaxed
seam (same introspection-only contract as the existing pulse counters) that bumps `CPU_IDLE[cpu]`.
`__secondary_rust_virt` calls it once **before** the first `WFI` (so the BSP's bring-up summary can
witness `idle > 0` deterministically) and again on **every wake**, so the bar tracks the core staying
parked-idle. No scheduling-path change; no counter removed; a core that later runs the scheduler still
accrues busy/idle normally through `dispatch_next`.

**Determinism.** The park-entry bump happens strictly after the core publishes `CORE_READY`, and the
BSP formats its summary only after a full BSP→AP ping round trip + the AP→BSP verdict — a multi-ms
wall-clock gap. Note the precise ordering: IRQs are unmasked (`exceptions::enable_irq`) *before* both
`CORE_READY` (Release) and the park-entry `note_core_idle`, so the AP→BSP synchronization edge (the
SGI the BSP waits on) can in principle be established at a program point *before* the first `CPU_IDLE`
bump; the witness's `Relaxed` load is therefore not *memory-model-guaranteed* to observe that first
bump. The load-bearing guarantee is instead the **in-loop re-park bump** — each WFI wake (the BSP→AP
ping is exactly such a wake) bumps `CPU_IDLE` again inside the loop, and every real Orin/vug window
sees many such wakes. So `busy + idle > 0` is what the witness asserts, not an exact count. A `(0,0)`
read would be an ordering finding — **fail-loud (`FAIL`) + STOP + report**, never papered over with a
sleep; the fail-loud stance is what keeps the (theoretical) relaxed-load race safe.

**The QEMU gate (not metal-only).** The `virt` GICv3 path runs the *same* `__secondary_rust_virt`
park, so `UNAOS_GICV3=1 ./arroyo test-arm` proves the fix: after `3/3 secondaries online`, the BSP
reads each secondary's pulse counters back and emits
`:: AARCH64 SMP: per-core idle heartbeat PASS — 3 online APs report idle (not pinned) ::` with a
per-AP `busy=0, idle=N` breakdown (observed `idle=2`: park-entry bump + one BSP→AP-SGI wake). CAPSTONE
6/6 and the 3/3 secondary bring-up are unchanged. The real Orin `start_secondaries` 6-core path
parks through the identical `__secondary_rust_virt`, so the same honesty holds on metal — the live vug
pixels (parked APs' bars reading idle/0% busy instead of pinned) are the **accruing metal witness**,
not this arc's gate.

**Gates green:** `./arroyo check` both arches × {knob-off, `UNAOS_TEGRA=1`}; `UNAOS_GICV3=1
./arroyo test-arm` CAPSTONE 6/6 + 3/3 secondaries + heartbeat PASS; `./arroyo test-arm` virt v2
MISSION; `./arroyo kernel8-test` 0-FAIL (the shared-`sched.rs` regression gate; `check` skips
baremetal); `esp-jetson` links, `tegra:` count 109.

### ORIN-SMP busy-heartbeat — cooperative scheduled work on the virt secondaries (the idle-heartbeat's other half)

The idle-heartbeat above proved only that a *parked* online secondary reads honest **idle**
(`busy=0, idle>0`, not the pinned `(0,0)`). Its complement — that an online secondary can actually
**run scheduled work and read busy** — is the QEMU-testable slice of *"SMP scheduling on `virt`"* (long
named a later step: the secondaries are brought up but otherwise only park). This arc lands that slice.

**Cooperative only — and why that is the honest QEMU half.** A `virt` secondary runs at **EL2** and has
no per-core generic-timer tick (arming one would double-count the shared `TICKS` clock — deferred, see
above). So preemptive multi-core scheduling stays the **metal-only** proof. But *cooperative*
scheduling needs no timer and no IRQ: `switch_context` is EL-neutral (callee-saved + SP, no `eret`),
and a run-to-completion task (yield/exit only) never blocks or sleeps. This is exactly how the boot-core
CAPSTONE and the Pi CAPSTONE already run cooperatively under QEMU. So each secondary runs **one bounded
cooperative pass** over a finite, BSP-pre-staged queue, then parks idle as before.

**Mechanism (additive, in-lane; `sched.rs` + `smp_virt.rs`).**
* BSP, after the ping proofs: `sched::stage_secondary_work(cpu, n)` spawns `n` cooperative probe tasks
  pinned to each online secondary's run queue, then `sched::secondary_work_go()` releases them.
* Secondary, right after its AP→BSP ping and **before** the idle park: `sched::run_secondary_work(core)`
  spins (IRQ unmasked — the BSP→AP ping still lands) until released, then `run_until_empty(core)` drains
  its queue (real `dispatch_next` dispatches, each bumping `CPU_BUSY[core]`), then sets a per-core
  `SECWORK_DONE` flag.
* BSP waits on the completion **count** (`secondary_work_done == expected`) with a generous finite
  backstop (~2 s) before reading the meter — so the busy witness never races an un-run core, and never
  flakes when the host is loaded (a fixed short ceiling did; see Shared-tail safety below).
* Run queues are per-CPU; a secondary drains **its own** queue and never contends the boot core's
  (which runs the JC3 CAPSTONE). No scheduling-path change; no counter altered; the idle-heartbeat
  seam and the deferred timer-stretch invariant are untouched.

**The QEMU gate.** `UNAOS_GICV3=1 ./arroyo test-arm` now emits, per online AP,
`AP <n> pulse (busy=8, idle=2) ran+idle` (`busy=8` = 2 probe tasks × 4 dispatches each: 1 initial +
3 yields) and both witness lines:
`:: AARCH64 SMP: per-core idle heartbeat PASS ...` **and**
`:: AARCH64 SMP: per-core busy heartbeat PASS — 3 online APs ran cooperative scheduled work ::`.
The idle-heartbeat asserts `idle > 0`; the busy-heartbeat asserts `busy > 0`; a `(0,0)` or bare
`busy=0` read fails **loud** (`FAIL`), never papered over. CAPSTONE 6/6 and the 3/3 bring-up are
unchanged.

**Shared-tail safety (metal + probe).** `__secondary_rust_virt` is the *shared* real-entry tail for
the `virt` `start_secondaries`, the real Orin `start_secondaries`, AND the SMP-probe legs — but
only the `virt` BSP arms the work (`SECWORK_ARMED`, set once before any `CPU_ON`) and calls
`secondary_work_go`. So `run_secondary_work` returns immediately on the tegra/probe paths (not armed →
**no wait at all**), while an armed `virt` secondary waits on `secondary_work_go` under a generous
finite backstop (~1 s). Every wait is a finite safety backstop, not the normal-case timing (which
completes in microseconds when the host is idle) — so the witness stays **deterministic even under
heavy host load** (proven at 8× CPU oversaturation), where the earlier fixed ~20 ms one-shot ceiling
flaked (slow-to-arrive secondaries missed the window and parked idle → spurious `busy=0` FAIL). No
path can hang a core, the failure mode an unbounded spin would introduce on every non-`virt` caller.
**Consequence:** on real Orin today
the secondaries still park *idle* (the tegra path stages no work), so metal shows the idle bar, not a
busy one. A **live vug busy bar on a metal secondary** requires the tegra bring-up to also stage +
release cooperative work — a small, attended follow-up (staging cooperative EL2 work on real Orin
secondaries wants a metal sitting to confirm), NOT claimed done here.

**Deferred (unchanged by this arc):** preemptive multi-core scheduling on the secondaries (per-core
timer tick + IRQ-driven `timer_preempt`) remains the metal-only step; it lands with a per-core-only
tick path in `timer.rs` (the shared-`TICKS` double-count containment named above), outside this lane.

**Gates green:** `./arroyo check` both arches; `UNAOS_GICV3=1 ./arroyo test-arm 40` = 3/3 secondaries
+ idle-heartbeat PASS + **busy-heartbeat PASS** + CAPSTONE 6/6; `./arroyo test-arm 22` MISSION;
`./arroyo kernel8-test` 44 PASS / 0 FAIL (shared-`sched.rs` unregressed on the Pi — its APs run the
full `run()` loop via `start_aps`, an untouched path).

### ORIN-SMP-RUN — routing the tegra/virt secondaries into the preemptive `run()` loop (SCHED-BAL participation)

The busy-heartbeat arc named its own deferral: *"preemptive multi-core scheduling on the secondaries
… remains the metal-only step."* This arc lands it. After the SCHED-BAL balancer (work-stealing +
wake/spawn placement) merged, the balancer places and steals **only** onto cores that entered
`sched::run()` and set `ONLINE[cpu]`. The `virt`/tegra secondaries did their per-core bring-up + the
one-shot cooperative pass (`run_secondary_work`) and then **parked in WFI without ever entering
`run()`** — so on Orin one core (the boot core, running the cooperative CAPSTONE) stayed hot and the
five secondaries stayed parked and invisible to the balancer.

**The change (`__secondary_rust_virt` + one new `sched.rs` entry).** The shared secondary-entry tail
now, after `run_secondary_work(core)`, calls **`sched::secondary_run(core)`** (a thin `-> !` wrapper
around the private `run()`) instead of the old `note_core_idle` + WFI-park loop. `run()` sets
`ONLINE[cpu]` first thing, so a previously-parked secondary becomes a full SCHED-BAL participant: the
balancer may place woken/spawned migratable work on it and it steals from busier cores when idle.
The entry shape, per-core stack discipline, and every bring-up witness line (`AP N online`, the
BSP→AP/AP→BSP SGI proofs, CAPSTONE) are unchanged — only the terminal park is replaced.

**Why not `wait_and_run` (the Pi model).** The Pi AP path enters via `wait_and_run`, which gates on
`SCHED_GO`. The tegra/virt BSP never publishes `SCHED_GO` on the `CPU_ON` path (its boot core runs
the cooperative CAPSTONE via `run_capstone_boot_core`, not `run()`), so gating there would leave the
secondaries parked and never-`ONLINE` — defeating the arc. `secondary_run` enters `run()` immediately;
this is safe because the cooperative pass already drained any BSP-staged startup queue before the call.

**Housekeeping audit — what `run_secondary_work` still owes.** On the tegra/probe paths it is a no-op
(not armed → immediate return); on `virt` it drains the staged cooperative-probe queue (`CPU_BUSY`)
and sets `SECWORK_DONE`. Both still happen (the call is kept, before `run()`), so the BSP's
busy-heartbeat witness is unchanged. The removed `note_core_idle` park loop fed `CPU_IDLE` for the
CPU-pulse meter; that duty is **subsumed by `run()`'s idle path**, which bumps `CPU_IDLE` on every
empty dispatch. In the GICv3 capture each AP now reads `pulse (busy=8, idle=2) ran+idle` — `idle=2`
(vs the `idle=1` a bare cooperative pass leaves) is the direct witness that `run()` is now iterating.
`note_core_idle` is retained as a general introspection helper (no live caller).

**Timer deferral held (JC3).** AP periodic ticks stay deferred — a second core arming the shared tick
clock double-counts the wall-clock budgets — so `run()`'s idle WFI wakes on the reschedule SGI, not a
local tick. That is sufficient: `make_ready`/`spawn_balanced` poke the target with `IPI_RESCHED`, so
newly-placed or stealable work always breaks the WFI. The JM6 EL2→EL1 boot-core drop and
`run_capstone_boot_core` are untouched (the secondaries run the scheduler at EL2, EL-neutral).

**QEMU witness.** `UNAOS_GICV3=1 ./arroyo test-arm 30`: the SCHED-BAL witness now reads
`3 online cores, 4 core(s) ran work` (was `0 online cores` — no core entered `run()`); per-core
`c1/c2/c3 busy=8 steals=0` (steals 0 on `virt` — no migratable balancer work is staged there, so the
line is the structural marker). On real Orin, migratable work staged across the six cores is the
accruing metal witness: a previously-parked core showing `busy>0` / `steals>0` in the SCHED-BAL line.

**Gates green:** `./arroyo check` both arches; `UNAOS_TEGRA=1 ./arroyo check` both arches;
`UNAOS_GICV3=1 ./arroyo test-arm 30` — no FAIL/SERROR/PANIC, all `AP N online` + `pulse … ran+idle` +
idle/busy heartbeat PASS + CAPSTONE 6/6 present; `./arroyo kernel8-test 35` + `mbench --replay …
--spec pi4-regression.spec` = **46/46, 0 forbidden** (shared `sched.rs`/`smp_virt.rs` unregressed on
the Pi — its `smp.rs` `wait_and_run` path is untouched).

**Metal-owed.** The Orin bench: stage migratable work across the six cores and read the SCHED-BAL
line for `busy>0` / `steals>0` on the formerly-parked cores (`awk '/SCHED-BAL/' <log>`).

### VUG-HONESTY — the parked-core *display* completion (the heartbeats' third leg)

The two heartbeats above made the *counters* honest: a parked online secondary reads `idle > 0`, and
one that ran cooperative work reads `busy > 0`, so the BSP's one-shot boot witness never sees the
pinned `(0, 0)`. But that is not the whole story the **live** meter tells. `vug`'s CPU-pulse meter
(`CpuPulse::refresh` in `vug.rs`) does not read the cumulative counters — it samples their **per-window
deltas** (~5×/sec) and shows `db/(db+di)` per core. And there sat a residual display-honesty defect the
counter fixes did not reach:

**The residual.** `refresh`'s fallback branch read: *"`db + di == 0` this window ⇒ this is the demo
core executing outside the scheduler ⇒ credit it the render loop's own busy%."* That is right for **one**
core — the core actually running the render loop, whose own counters freeze while it draws. It is wrong
for **every other** core with frozen counters. A parked EL2 `virt`/Orin secondary gets **no periodic
wake** (no per-core timer; `note_core_idle` bumps only at park-entry and on the rare BSP→AP SGI), so
between two 200 ms windows its counters do not move — `db + di == 0` — and the old code credited it
`own_load` too. Result: while the crystal spins at a high render busy%, *all* parked cores mirrored the
busy demo core and read **PINNED** — fabricated load on cores doing nothing. A never-online core `(0,0)`
read the same. This is the exact defect the R18 XCARVE metal witness flagged (*"parked cores' bars read
PINNED"*), surviving *below* the counter layer the heartbeats fixed.

**The fix (display-layer only; `vug.rs` + one additive accessor).** The pure decision now lives in
`vug::classify_load(db, di, is_demo, own_load)`:
* `db + di > 0` → honest busy fraction (unchanged — the scheduled path, incl. every x86 AP; never
  regressed).
* frozen **and** the demo core → its measured render load (the one legitimate `own_load` case).
* frozen **and not** the demo core → **`PARKED`** — a load-array sentinel, never a fabricated number.

The demo core is identified live via a new introspection accessor `sched::meter_current_cpu()` (a
`TPIDR_EL1/EL2` self-index on aarch64, the mirror `gs:[0]` self-index on x86 — same additive,
lock-free, no-scheduling-effect contract as `meter_cpu_count`/`meter_cpu_ticks`). A `PARKED` core draws
a **dashed, cooler track** (`draw_pulse_bar`) — deliberately distinct from an idle core's solid-dim
track, so *"idle 0%"* and *"never woken"* never read alike (the JD16/JD17 unset-≠-invent doctrine); the
`pulse` full-screen view prints `park` in place of a percent. No scheduler logic, no counter, and no
`note_core_idle` seam changed — this builds strictly **on** the merged heartbeats.

**The QEMU witness (deterministic, framebuffer-free).** `vug::parked_display_witness()` exercises
`classify_load` over the separating cases (busy, idle→0%, half, frozen-demo→render load,
frozen-non-demo→`PARKED`) and emits one line; it is wired into the `virt` CAPSTONE boot
(`run_capstone_boot_core`), so `test-arm` / the GICv3 suite print
`:: VUG-HONESTY: parked-core display witness PASS ... a frozen non-demo core reads PARKED (never the
demo core's load) ::`. The live parked-bar pixels on a real multi-core Orin panel are the accruing
**metal** witness, as before.

**Gates green:** `./arroyo check` both arches × {knob-off, `UNAOS_TEGRA=1`}; `UNAOS_GICV3=1 ./arroyo
test-arm 40` = 3/3 secondaries + idle + busy heartbeat PASS + **VUG-HONESTY witness PASS** + CAPSTONE
6/6; `./arroyo test-arm 22` MISSION; `./arroyo kernel8-test` CAPSTONE COMPLETE / 0 FAIL (shared
`sched.rs` unregressed on the Pi); `./arroyo test` (x86) MISSION, no behavioral change (the accessor
compiles the shared `refresh`; `vug` runs only on the GUI, so headless x86 is untouched).
---

### ORIN-SMP-DEFAULT — the 6-core bring-up is now the tegra DEFAULT (`UNAOS_NOTEGRASMP` opt-out)

Three rounds of SMP work — §ORIN-SMP-1..8 (entry shape, concurrency, wake position, image layout,
idle/busy heartbeats, count-based determinism) — are all proven, yet the shipping Orin image ran
workers on the boot core only because the real kick-off was gated behind the opt-*in*
`UNAOS_TEGRASMP=1`. This arc promotes the kick-off to the tegra **default** and turns the knob into an
opt-*out*, mirroring the PORTSW-1/SMOLNET default-ON/negative-knob policy.

**What changed — build scripts only; no kernel source, no scheduler logic.** The `tegrasmp` cfg
already fully gates the kick-off (`smp_virt.rs::start_secondaries` + the `fdt_tegra` `/cpus`
enumerator, §ORIN-SMP-3), so the promotion is entirely a matter of *which features the build pushes*:

- **`unaos/arroyo`.** Any tegra build now arms `tegrasmp` by default: the `esp-jetson` target (which
  force-adds `tegra`) also force-adds `tegrasmp` unless opted out, and a `UNAOS_TEGRA=1` build adds
  `tegrasmp` unless opted out. `UNAOS_NOTEGRASMP=1` suppresses the push → the tegra image runs
  boot-core-only, byte-identical to the pre-flip baseline. `UNAOS_TEGRASMP=1` still arms it explicitly
  (back-compat; byte-identical to the new default).
- **`unaos/builder/src/main.rs`.** Parity mapping only — the x86_64 builder never produces aarch64
  tegra media (arroyo's `esp-jetson` does), so it maps the explicit `UNAOS_TEGRASMP=1` knob for
  sync-completeness; `UNAOS_NOTEGRASMP` is a no-op there.
- **`unaos/crates/kernel/Cargo.toml`.** `tegrasmp = ["tegra"]` unchanged; the doc comment records the
  default-on policy.

**Byte-identity (proven, not claimed).** Because the change only remaps env→features and the kernel
source is untouched, the new default's ELF is byte-identical to a pre-arc `UNAOS_TEGRASMP=1` build, and
the `UNAOS_NOTEGRASMP=1` opt-out is byte-identical to the pre-arc default. Verified in-tree at this
arc: default `esp-jetson` and explicit `UNAOS_TEGRASMP=1 esp-jetson` produce the same `kernel.elf`
(`sha256 bde59b4f…`); the `UNAOS_NOTEGRASMP=1` opt-out is the distinct boot-core-only baseline
(`sha256 cb7df0a4…`), `tegra:` count 109, zero `ORIN-SMP-3` strings.

**Gates green:** `./arroyo check` both arches × {default, `UNAOS_NOTEGRASMP=1`, `UNAOS_TEGRA=1`};
`./arroyo test-arm` MISSION SUCCESS (virt unaffected — tegrasmp is tegra-only, never on the virt
board); `UNAOS_GICV3=1 ./arroyo test-arm` CAPSTONE 6/6 + idle + busy heartbeat PASS + VUG-HONESTY
witness PASS (workers on the real virt secondaries by default, independent of the tegra flip);
`./arroyo kernel8-test` 43 PASS / 0 FAIL (Pi unaffected — a tegra-only default flip).

**Not the stick default yet.** Per the §ORIN-SMP-7-addendum standing rule, a tegra image becomes the
metal boot-stick default only after a clean multi-boot metal record. The staged candidate is a
`DEFAULT-CANDIDATE pending metal record`; this arc ends at staging + the sitting note, and does **not**
declare it the stick default. (The xHCI-takeover wall of §JETSON-XCARVE is image-layout-sensitive; a
new default layout may sample it — that is expected wall data, not an arc failure. QEMU cannot fire it.)

### ORIN-SMP-3-PARK — the intermittent bring-up park: the ESR decode + the SMPMARK discriminator (`UNAOS_SMPMARK`, instrument-only)

§ORIN-SMP-DEFAULT promoted the 6-core kick-off to the tegra default with one failure still open: on a
minority of SMP-armed boots the board dies during secondary bring-up, before the run reaches the JM6
drop. This section records what the park's own syndrome says, and the instrument that names which side
of the PSCI wake it happens on.

**The rate, corrected.** Measured **2 parks / 3 clean** at the kick-off across the boot5b–5c window
(2026-08-21/22), and **~30% across the whole record**: 2 parks / 2 boots on 2026-07-15 (the §ORIN-SMP-3
STOP record), 1 park / 2 clean on the 2026-07-17 R21b sitting, 0 parks / 6 clean in the 2026-07-16
SMP-8 sitting. A session note put this at "3 of the last 4"; that is too high and is retired here. The
figure is load-bearing rather than cosmetic — it sets how many flights a one-shot discriminator needs
before it is worth arming, and at ~30% a single armed boot has a ~70% chance of returning a *clean*
trace that convicts nothing.

**The unread evidence: the ESR, decoded.** Every park prints the same ATF line, and it has been carried
verbatim in captures since 2026-07-15 without once being decoded:

```
ERROR:   Exception reason=1 syndrome=0x82000010
```

`syndrome=0x82000010` = **EC=0x20** (INSTRUCTION abort from a *lower* EL), **IL=1**, **IFSC=0x10**
("synchronous external abort, not on a translation-table walk"). The fault is an instruction **FETCH**
external abort — not a data abort, not a translation fault. That decode is what makes the hypothesis
below testable at all, because it excludes every data-side theory the arc had been carrying.

**H1 — the MMU-off Device-nGnRnE fetch window.** A PSCI-woken AP resets with `SCTLR_EL2.M = 0` and
`SCTLR_EL2.I = 0`. Per ARM ARM D5.2.9, with stage-1 translation disabled data accesses are
Device-nGnRnE, and instruction accesses are Device-nGnRnE while `SCTLR_ELx.I == 0`. So the AP's ~40
instructions between its PSCI reset and the `msr SCTLR_EL2` inside `enable_mmu_virt` are Device-nGnRnE
instruction fetches — one fabric transaction each, spread over two pages ~28 KiB apart — plus ~10
Device loads and 1 Device store: **≈51 I/O-routed transactions per woken core**. That is the only
Device-typed instruction fetch anywhere in the boot, and the only construct in the boot that matches
EC=0x20.

**What the layout axis already excluded.** boot5c flights #1 (park) and #2 (clean) shared
`VBAR_EL2 = 0x25b115800` and `TTBR0 = 0x25b26a000` — same binary, same physical load base, minutes
apart, opposite outcomes. An image-layout theory cannot explain that pair; a timing/attribute theory
must. (This is the same discipline §ORIN-SMP-8 applied to the layout axis, and it closes it here.)

**Why marks and not more logging.** The existing per-core `CPU_ON … -> SUCCESS` line is ~95 chars ≈
8.2 ms of UART at 115200 8N1. Under H1 the AP powers up and faults well *inside* that window, so a
capture that ends mid-line cannot distinguish "the SMC never returned" from "the SMC returned and the
AP killed the box while the BSP was still printing". Three short tags, emitted with `serial_print!`
(no newline, minimal format work, minimal lock hold), collapse that ambiguity:

| mark | emitted where | what its presence proves |
|---|---|---|
| `:P:` | `start_secondaries`, immediately after the publication block (ctx capture + `SEC_CTX` clean + stack `DC CIVAC` sweep) | the BSP survived publication and is about to issue `CPU_ON` |
| `:R<idx>:` | same function, immediately after `psci_cpu_on` returns for linear index `<idx>` | the `CPU_ON` SMC **returned** to the BSP |
| `:A:` | `__secondary_rust_virt`, immediately after `enable_mmu_virt` | that AP crossed MMU-off → MMU-on, i.e. survived the Device window |

**Reading a parked capture — what each possible tail proves:**

| capture tail | verdict |
|---|---|
| `ORIN-SMP-3 enumerated core 5 …` then RAS | the BSP publication block itself died; no `CPU_ON` was ever issued. Suspect the `DC CIVAC` sweep over `SECONDARY_STACKS` or `capture_secondary_ctx`. **REFUTES H1.** |
| `:P:` then RAS | publication survived; the very first `CPU_ON` SMC did not return. The fault is inside PSCI/ATF or the SMC path, **on the BSP** — not our AP entry code. **REFUTES H1.** |
| `:P::R1:` then RAS, with **no** `:A:` | the SMC returned cleanly *and* the AP never reached the far side of `enable_mmu_virt`. The AP died in its MMU-off window. **CONVICTS H1**, and localises the fault to the entry stub + `enable_mmu_virt` — ~40 instructions of known text. |
| `:P::R1::A:` then RAS | the AP got the MMU on and died *after*. **H1 REFUTED** as the cause; look downstream at `exceptions::install`, `percpu::init`, `gic::init_secondary_v3` (the first non-BSP redistributor touch), or the AP's first cacheable access. |

A clean flight reads `:P::R1::A::R2::A:…`. **Caveat, load-bearing:** the interleaving order of `:R<n>:`
against an earlier core's `:A:` is a two-cores-one-UART race by construction and carries **no meaning**.
Only the **presence** of a tag and the **last tag before the park** are evidence — never the order.

**The honest limit of `:A:`.** It runs *before* `exceptions::install()`, so the AP's `VBAR_EL2` is still
the firmware's. An abort taken between the PSCI reset and that point — including one taken by
`serial_print!` itself — is reported by ATF/UEFI, not by us. That is exactly the park's own signature,
and it is why the mark is a presence/absence oracle rather than a handler. It sits at the first
instruction where a spinlock is legal at all (`ldxr`/`stxr` with the MMU off is CONSTRAINED
UNPREDICTABLE), i.e. the earliest point an AP can say anything.

**Gating and byte-identity.** Every mark is `#[cfg(feature = "smpmark")]`, armed by `UNAOS_SMPMARK=1`;
default OFF the marks vanish and the tegra image is byte-identical to baseline. All three are *appended
to a pre-existing source line* rather than given lines of their own — written the natural way the
disarmed image differed in 8 bytes, every one a panic `Location` line-number constant belonging to code
further down `smp_virt.rs` (the same Location-shift defect the `serial.rs` DARKWIN-GUARD tail mod and
the `sched.rs` VUGFIX one-liner are shaped to avoid). If you edit a mark, keep it on its host line. The
armed configuration is type-checked by the `arm-tegra-smpmark` leg of `KERNEL_CFG_MATRIX` (16 legs).

**Spec wiring.** `unaos/scripts/specs/jetson-sync1.spec` carries the three marks as `OPTIONAL` — a
`REQUIRE` would red every *unarmed* boot, failing on configuration rather than on health — plus a
`FORBID` on the `Exception reason=1 syndrome=0x82000010` signature so a parked flight is named rather
than inferred from a pile of missing `REQUIRE`s. `:P:` is anchored `^:P:` there because a bare `:P:`
takes a false hit on a pre-existing `KERNEL HEAP ALLOCATED :P: released cores …` line.

#### VARIANT C — the `desk1` signature, first recorded 2026-08-28

A third distinct fault signature at this same seam, from the 2026-08-26 desk sitting
(`~/unaos-bench/capture/line-acm0/raw.log` at offset **+7621395**, leg `desk1` at `f3df7ff`, knobs
FURN+FACE+INPUT+EL1AP+LOCKFIX+RAST, conwin OFF). It is recorded because neither known signature matches
it: before this entry `grep -r` over `docs/` and `unaos/` returned **zero** hits for both `0xbe000411`
and `0x68000d04`.

Position is identical to the park: the last kernel line is
`ORIN-SMP-3 enumerated core 5 aff=0x00010300`, there is **no `CPU_ON` line at all**, and then two RAS
records and a doubled `Powering off core`.

```
ERROR:   Exception reason=0 syndrome=0xbe000411
ERROR:   RAS Uncorrectable Error in IOB, base=0xe010000:
ERROR:   	Status = 0xec000612
ERROR:   SERR = Error response from slave: 0x12
ERROR:   	IERR = CBB Interface Error: 0x6
ERROR:   	Overflow (there may be more errors) - Uncorrectable
ERROR:   	MISC0 = 0x44062040
ERROR:   	MISC1 = 0x6454870000000000
ERROR:   	MISC2 = 0x0
ERROR:   	MISC3 = 0x0
ERROR:   	ADDR = 0x8000000000000000
ERROR:   sdei_dispatch_event returned -1
ERROR:   RAS Uncorrectable Error in ACI, base=0xe01a000:
ERROR:   	Status = 0x68000d04
ERROR:   SERR = Assertion failure: 0x4
ERROR:   	IERR = SNOC Write Error: 0xd
ERROR:   	Overflow (there may be more errors) - Uncorrectable
ERROR:   sdei_dispatch_event returned -1
ERROR:   Powering off core
ERROR:   Powering off core
```

Against the two known signatures, with the park column taken from the same sitting's `desk2` leg
(+7689131) so the comparison is one board on one afternoon:

| field | **VARIANT C** (`desk1`) | the park (`desk2`) | the `bg`-verb fault |
|---|---|---|---|
| `Exception reason=` | present — `reason=0 syndrome=0xbe000411` | present — `reason=1 syndrome=0x82000010` | **absent entirely** |
| IOB `Status` | `0xec000612` | `0xe4000612` | `0xec000612` |
| IOB `SERR` / `IERR` | slave `0x12` / CBB Interface `0x6` | slave `0x12` / CBB Interface `0x6` | — |
| IOB `Overflow` | **set** | not set | — |
| IOB `MISC0` / `MISC1` | `0x44062040` / `0x6454870000000000` | `0xc4520040` / `0x22cc870000000000` | — |
| IOB `ADDR` | `0x8000000000000000` | `0x8000000000000200` | `0x8000000000000000` |
| ACI `Status` | `0x68000d04` | `0xe8000904` | — |
| ACI `SERR` / `IERR` | Assertion failure `0x4` / **SNOC Write Error `0xd`** | Assertion failure `0x4` / FillWrite Error `0x9` | SNOC Write Error `0xd` |
| ACI `ADDR` | **no `ADDR` line emitted** | `0x8000000000000200` | — |

**It is NOT the `bg`-verb fault, and the discriminator is the `Exception reason=` line.** The trap is
worth stating because variant C carries all three of the `bg`-verb fault's quoted values —
`Status 0xec000612`, `SNOC Write Error 0xd`, `ADDR 0x8000000000000000` — so a value-wise match looks
convincing. They are **split across two different records**: the `Status` belongs to the IOB record,
whose `IERR` is CBB Interface Error `0x6`, and the SNOC Write Error belongs to the ACI record, whose
`Status` is `0x68000d04`. No single record in variant C reproduces the `bg`-verb pairing. The `bg`-verb
fault additionally carries no `Exception reason=` line at all, and variant C carries one, which settles
it on its own. This is the exact confusion §ORIN-RAS-ADDR's corollary was written to prevent.

**Both ADDR values here are sinks, not locations.** Per §ORIN-RAS-ADDR, strip bit 63: variant C's
residue is `0x0` and the park's is `0x200`, and both are in that section's named sink set
(`0x0`, `0x200`, `0xb5c`). Neither names a place in DRAM; each says only that the transaction matched
no region. **Do not chase either.** Per the same corollary, no witness or spec rule keys on them —
variant C's discriminating key is `Exception reason=0 syndrome=0xbe000411` plus the ACI
`Status = 0x68000d04`.

⚠ **SMPMARK was NOT armed on this sitting, so the reading table above does not apply to variant C.**
`grep -ac ':P:'` returns 0 on all five desk-leg windows, and every `:P:` occurrence in `raw.log` lies at
offsets 6153632–7255955, i.e. before `desk1` begins at +7621395. The desk1 and desk2 tails match the
first row of *"Reading a parked capture"* textually (`enumerated core 5 …` then RAS), but that row's
verdict — publication died, no `CPU_ON` was ever issued, **REFUTES H1** — requires the marks to be
armed and absent. With the instrument off, their absence is a fact about the build, not about the boot.
**Variant C therefore leaves H1 neither convicted nor refuted**, and an `UNAOS_SMPMARK=1` re-flight is
what it is owed.

**Rate.** Both parked legs are already counted as ordinary parks in the ~30% figure at the head of this
section. Variant C has no rate of its own — it is one occurrence. Nothing yet distinguishes whether it
is a separate defect or the same one presenting differently, and one sample cannot say so.

**Provenance note.** This sitting's two parks were briefly read as convicting the `orinfurn` desktop
knob. They do not: that seam prints an unconditional entry line and never printed it on any leg, and the
2-of-5 split sits within this section's own ~30% base rate. The arithmetic and the retraction are in
[`08_VIDEO/orin-desktop.md`](../08_VIDEO/orin-desktop.md) §3.12.1.

### ORIN-RAS-ADDR — reading a Tegra RAS `ADDR` field: it is sometimes a location and sometimes a sink

A rule this file has so far only half-recorded, written down because reading it wrong cost this lane a
wrong claim to a peer seat.

**The field has two meanings and the format does not tell you which.** Both readings are already
documented here, separately:

* **As a SINK.** §ORIN-NET-4 / NET-4m records `ADDR 0x8000000000000200` as the CBB/IOB fabric sink for a
  transaction that matched **no region** — the real address is *stripped* and what remains (`0x200`) is
  the slave-error terminal, not a place in DRAM. The same value appears in the ORIN-SMP-3 park, in the
  SMP-4 legs, and in SMP-7.
* **As a LOCATION.** `mmu_tegra.rs:136` (§XCARVE-10) records boot-34-retry hitting SNOC Carveout
  Uncorrectable + ACI FillWrite at `ADDR 0x800000026c6be4a0` → PA `0x26c6be4a0` — a **real** address,
  and the whole XCARVE-9→10→11 widening chain was driven by taking it as one.

**The reading rule.** Strip bit 63 (set in both cases — it is a fabric tag, not part of the address) and
look at what remains. A residue that lands inside a known DRAM span is a **location** and may be acted
on; a small constant residue (`0x200`, `0x0`, `0xb5c`) is a **sink** and names only *that the transaction
matched nothing* — it is evidence about routing, never about a place. The trap is that a low round
residue is exactly where the two readings are indistinguishable by inspection: `0x…0200` is both a
plausible stripped sink and a syntactically valid low address, and nothing in the record disambiguates
it. **When the residue is small and round, the ADDR is not a lead** — resolve it from the accompanying
`IERR`/`SERR` pair and the boot's own position instead, and say which reading you took.

**Corollary, learned the hard way: never key a witness or a spec rule on an ADDR value.** Two different
faults on this board share `0x8000000000000200`, and two different faults share the *shape*
`0x8000000000000000`. The ORIN-SMP-3 park is `Status = 0xe4000612` / `SERR` slave-error `0x12` / `IERR`
CBB Interface Error `0x6`, and carries an `Exception reason=1 syndrome=0x82000010` line; the `bg`-verb
fault is `Status = 0xec000612` / `IERR` SNOC Write Error `0xd` / `ADDR 0x8000000000000000` and carries
**no** `Exception reason=` line at all. Key on the syndrome and the `IERR`/`SERR` pair, and **write the
boot id beside every quoted RAS line** — a quoted syndrome with no boot id is what produced the
cross-seat disagreement this rule exists to prevent.

### IRQEL-RT2 — the EL1 one-shot proof is CORE-scoped: an AP answered, the routing was never wrong

**The report.** Metal boot 5c printed, honestly,
`:: IRQEL-RT: one-shot proof IRQ taken at EL2 — NOT the EL1 proof (investigate) ::`
(`capture/line-acm0/orin.log:8311`). Every routing mechanism was then audited and found **correct**:
`HCR_EL2` cleared at the JM6 drop (IMO/FMO/AMO/TGE all 0), `CNTHCTL_EL2` EL1PCTEN/EL1PCEN set, `CNTP_*`
rather than `CNTHP_*`/`CNTV_*`, GIC PPI 30 banked per core, DAIF masked across the drop,
`SPSR_EL2`/`ELR_EL2` landing witnessed at EL1.

**The defect was SCOPE, not routing.** `EL1_PROOF_ARMED` was a machine-global `AtomicBool` on a machine
that had stopped being single-core. §ORIN-SMP-3 runs **before** the JM6 drop and brings five secondaries
online that (a) stay at EL2 — `smp_virt::secondary_entry` calls `exceptions::install()` there, which
sets `HCR_EL2.IMO|FMO|AMO` so their physical IRQs target EL2 — and (b) each arm their own 250 Hz PPI 30
via `arm_this_core_ap`. That is ~1250 timer IRQs/s entering the same dispatch from cores that never
dropped. The boot core set the flag; the first AP tick consumed it, read `CurrentEL` **on that AP**, and
printed EL2. The boot core's one-shot is a full 4 ms out while each AP's next tick is uniform in
[0, 4 ms), so an AP wins with probability ~1 — **deterministic, not flaky**. The instrument was right;
its window's scope was wrong.

**The fix.** `EL1_PROOF_CORE: AtomicU32` (`u32::MAX` = disarmed) holds the *arming core's* `cpu_index`;
the intercept returns early for any other core, so every other core's tick falls through to `on_tick`
unchanged. The `CurrentEL` test is byte-for-byte unchanged and the guard is strictly upstream of the
verdict, so **the proof can still fail**: if the arming core's own IRQ lands at EL2 the failure verdict
still prints. The change converts a spurious FAIL into either a real FAIL or an INCONCLUSIVE — never
into a PASS.

**Collateral fixed with it.** The old intercept's `msr CNTP_CTL_EL0, xzr` ran on whichever core answered
— i.e. on an **AP** — permanently killing that secondary's only wake source while `AP_LOCAL_TICK` still
told `hlt` it had one: a wake-less WFI park on one of five cores, every boot.

**Why the drop stub now latches four EL2 registers.** The adjudicating `[irqel2a]` snapshot must print
`HCR_EL2` / `CNTHCTL_EL2` / `ICC_SRE_EL1` / `ICC_SRE_EL2` — `HCR_EL2.IMO` being *the* bit that decides
whether an IRQ taken at EL1 targets EL1 — but an `mrs` of an EL2 register from EL1 is **UNDEFINED** and
would fault into the very vectors under test. So `boot_tegra::jm6_el2_latch` captures them into RAM at
the last instant they are readable, inside the JM6 drop asm, and the snapshot reads them back from
there. `[irqel2b]` (the GIC view) is printed *second* on purpose: it is the only part performing an
`ICC_*_EL1` access at EL1, which is UNDEFINED unless `ICC_SRE_EL1.SRE == 1` — a bit `[irqel2a]` has
already put on the wire, and when the latch says `SRE == 0` the snapshot is **skipped and says so**
rather than taken.

**Status: the EL1 arm remains unproven on metal.** No capture in the record carries `first IRQ taken at
EL1`, and none carries `proof INCONCLUSIVE` or `[irqel2a]` either — the FAIL branch is the only one
metal has ever printed, and IRQEL-RT2 is the reason to expect that to change. The spec models the
outcome as a genuine three-way rather than a required PASS: the PASS line is `PENDING`, and the FAIL and
MISS lines are `OPTIONAL` — never `FORBID`, because an honest negative result must not red a flight, and
never `PENDING`, because a matched `PENDING` advises "consider promoting to REQUIRE", which is exactly
wrong for a fault path. The proof's ability to fail without being suppressed is its most valuable
property. Only the *arm* line is `REQUIRE`, and only because it is unconditional on a tegra image and
sits on the same `main.rs` statement strictly ahead of `run_capstone_boot_core(0)`, whose
`CAPSTONE COMPLETE` is already required.

### ORIN-SDMMC — Tegra234 microSD-slot SDMMC controller READ-ONLY recon (`UNAOS_SDMMC`, knob-gated; the installer line's first rung)

**Context — the installer line.** The Orin devkit is the "mule" for a UnaOS-native installer: it has the
microSD slot, and the goal (a later arc) is to write the card **from a booted UnaOS** (boot the validated
USB stick → flash the card in place → verify by content → reboot). An installer is storage-target bring-up
+ partition/format + payload write + verify. ORIN-SDMMC-1 is the **first rung**: the NET-1 house pattern of
**read-only census before any touch**. It resolves the SDMMC controller, brings the SDHCI engine up to
card-identification, reads CID/CSD/capacity, and reads sector 0 — and **writes nothing to the card**. The
write path (a scratch-region → readback → real-write paranoia ladder) is a separate arc (SDMMC-2) behind
its own arm flag; the seated card is sacred until then.

**Driver:** `arch/aarch64/sdmmc_tegra.rs`, `sdmmc`-feature-gated, tegra-gated at the MMIO layer (the net4
witness pattern). Mirrors the proven Pi 4 `drivers::emmc2` SDHCI register/bit model — the BCM2711 "32-bit
view" register names ARE the standard SDHCI block (BLKSIZECNT 0x04, ARG1 0x08, CMDTM 0x0C, RESP 0x10.., DATA
0x20, PRESENT-STATE 0x24, CONTROL0 0x28, CONTROL1 0x2C, INTERRUPT 0x30, CAPS 0x40), which Tegra234 serves
identically. Mirrored, not copied: the base is DTB-resolved (no hardcode), and the Tegra vendor quirks are
documented rather than assumed away.

**The census design (M1–M3).**
- **M1 — FDT census + poison-honest probe.** A read-only DTB walk enumerates every SDMMC/SDHCI-compatible
  node (compatible `nvidia,tegra234-sdhci` / a `mmc@`/`sdhci@` node name), logging each candidate's `reg`
  base/size, `status`, `non-removable`/`cd-gpios` flags, and a bounded `compatible` ASCII view. The picked
  instance is the **enabled removable** one (the microSD slot; the on-module eMMC is `non-removable`), with
  the first-enabled instance as a documented fallback. No hardcoded base — the DTB decides. The controller
  window sits in the GiB-0 device window `mmu_tegra` already maps Device-nGnRE at boot (sdmmc1 @
  `0x0340_0000` « `0x4000_0000`), so it is reached without the pcie2 `map_mmio_window` path — guarded by a
  mapped-GiB check (never deref an unmapped address). Then, **before any write** (the NET-4b law), the
  `CAPABILITIES`/Host-Version registers are read and poison-checked (`0xffffffff`/`0xdeadbeef`/`0xa5a5a5a5`
  ⇒ absent decode ⇒ **honest refusal**, no reset, no writes).
- **M2 — SDHCI identification (READ-ONLY).** Reset, status-latch, 3.3 V bus power, card-detect (Present
  State bit 16; absent ⇒ an honest "no card seated" line, never a hang), 400 kHz identification clock, then
  the ladder CMD0 → CMD8 → CMD55/ACMD41 → CMD2 (CID) → CMD3 (RCA) → CMD9 (CSD) → CMD7 → CMD16, raising to
  the 25 MHz default-speed transfer clock. Prints the **CID** (manufacturer/OEM/product/revision/serial/
  date), the **CSD-derived capacity** (blocks + MiB, CSD v1/v2), and the negotiated **bus width/speed**
  (1-bit, default-speed). Every wait is CNTPCT-bounded.
- **M3 — sector-0 read census.** A single-block CMD17 READ into a 512-byte stack buffer, then the first 16
  bytes hex + a signature classification: **GPT-protective MBR** (0x55AA + first-partition type 0xEE),
  **FAT boot sector** (jump opcode + "FAT" type string), **MBR** (0x55AA), or **unknown**.

**Read-only by construction.** The module issues ONLY the identification ladder + CMD17 single-block READ.
There is no `cmd(24)`/WRITE_SINGLE_BLOCK, no CMD25, no ACMD6 bus-width write, no erase, no CMD6 switch — a
`grep` of the source for `WRITE`/`write_block`/`cmd(24)` finds nothing targeting card storage. The
controller-register writes it does make (SRST, clock, power, command issue) are the SDHCI machinery every
read needs; none is a write to the card's storage.

**Tegra vendor-quirk assumptions (documented; metal-pending).** (1) The firmware/BPMP already enabled the
sdmmc1 module clock + pad power (the bootloader read the card to boot); we drive only the standard SDHCI
internal-clock divider, never the CAR/BPMP clock or the Tegra vendor pad registers (≥ 0x100). If the
internal clock never stabilises, the diagnosis is "input clock gated" (a BPMP-clock MRQ, a later arc) —
surfaced, never worked around. (2) If `CAPABILITIES[15:8]` reads 0, a documented 200 MHz base is assumed
(logged); identification runs at 400 kHz then 25 MHz, so an inexact base only changes the divider. (3)
4-bit / high-speed negotiation is deferred (not needed to census the card).

**QEMU vs metal.** QEMU models no Tegra234 SDMMC controller, so the whole MMIO path is `tegra`-gated: a
`sdmmc`-standalone (virt) build does **zero MMIO** and prints one honest compiled-present witness line; only
`UNAOS_SDMMC=1 UNAOS_TEGRA=1` on real Orin silicon touches the controller. Correctness off-metal comes from
`arroyo check`, the QEMU regression non-regression (the tegra code is compiled out on virt), and faithful
adherence to the SD Physical Layer / SDHCI spec. Metal leg: census whatever card is seated (bench runbook
`scripts/orin-sdmmc1-bench.md`).

**Expected metal serial chain** (grep `SDMMC`):
```
:: SDMMC: ORIN-SDMMC-1 Tegra234 microSD READ-ONLY recon (DTB @0x… size=0x…) ::
:: SDMMC:   M1: candidate /bus@0/mmc@3400000 reg=0x03400000(size 0x10000) status=okay removable cd-gpios compat='nvidia,tegra234-sdhci|' ::
:: SDMMC:   M1: picked /bus@0/mmc@3400000 @ 0x03400000 (size 0x10000) as the microSD slot ::
:: SDMMC:   M1: controller window 0x03400000(+0x10000) is in the GiB-0 device window (already Device-nGnRE) ::
:: SDMMC:   M1: live SDHCI — CAPABILITIES=0x……… (base-clk … MHz, 8-bit=…, ADMA2=…), spec-version reg=0x… (SDHCI 4.0) ::
:: SDMMC:   M2: card detected (Present State 0x………) ::
:: SDMMC:   M2: CID manufacturer(MID)=0x… OEM(OID)='..' product(PNM)='.....' rev=0x. serial(PSN)=0x……… date=M/YYYY ::
:: SDMMC:   M2: capacity … blocks (… MiB, CSD v2), addressing block (SDHC/SDXC), v2 (CMD8 ok) ::
:: SDMMC:   M2: identified — RCA 0x…, bus 1-bit, default-speed (<=25 MHz) [4-bit/HS negotiation deferred] ::
:: SDMMC:   M3: sector 0 first 16 bytes = xx xx … ::
:: SDMMC:   M3: sector-0 signature = GPT-protective MBR (…) ::
:: SDMMC: ORIN-SDMMC-1 DONE — microSD censused: … blocks (… MiB, CSD v2), sector-0 … (READ-ONLY; no card write) ::
```

**Refusal / no-card signatures (all honest, all bounded — none is a bug to work around):**
- `M1: CAPABILITIES[…] = 0x… — POISON … recon REFUSED (no reset, no writes)` — the window is not a live
  SDHCI (open bus / carveout / firmware fill); the NET-4b read-before-write guard doing its job.
- `M2: no card seated (Present State …, Card-Inserted clear) — census done, nothing to identify` — an empty
  slot, the honest terminal state.
- `M2: internal clock never stabilised … the input clock is gated (BPMP-clock diagnosis)` — the vendor-quirk
  (1) fallback; scope a BPMP-clock arc, do not touch the CAR.
- `M1: no SDMMC/SDHCI-compatible node found` / `M1: controller window … outside the already-mapped GiB
  windows` — DTB resolution or reach refusal.

**STOP for the bench:** any RAS/SError line, or any `>>> … WRITE` announcing a card-storage write (there
must be **none** — this rung is read-only). See `scripts/orin-sdmmc1-bench.md`.

**Byte-identity.** `sdmmc`-off, the module + both call sites vanish; the tegra image is byte-identical to
baseline (zero `SDMMC` strings knob-off). Standalone feature — does not imply `tegra`/`pcie2`, so it runs on
both the metal tegra build (`UNAOS_SDMMC=1 UNAOS_TEGRA=1`) and the virt witness build (`UNAOS_SDMMC=1`).

**Gates green.** `./arroyo check` default + `UNAOS_SDMMC=1 UNAOS_TEGRA=1` + `UNAOS_SDMMC=1` (virt) all both
arches; knob-off `UNAOS_GICV3=1 ./arroyo test-arm 40` CAPSTONE 6/6, `./arroyo test-arm 22` + `./arroyo test
22` + `./arroyo kernel8-test` 0 FAIL; knob-on `UNAOS_SDMMC=1 UNAOS_GICV3=1 ./arroyo test-arm 40` prints the
witness line + CAPSTONE 6/6 intact. Landing: `review/unaos-orin-sdmmc1-LANDING.md`.

##### SDV1 — identifying an SD v1.x (SDSC) card (orin 24, ledger A49)

**What the bench showed.** render12 boot 2, with a 1.9 GB FAT card (label `UNAOS-DATA`, a plain FAT volume
with no UnaOS content) in the Orin's slot — the full extract is
[`docs/dev/evidence/orin24/sdv1-wire.txt`](../../evidence/orin24/sdv1-wire.txt):

```
:: SDMMC:   M2: card detected (Present State 0x01fb00f0) ::
:: SDMMC:   M2: CMD0 GO_IDLE ok ::
:: SDMMC:   M2: CMD8 no response (INTERRUPT=0x00018000) — SD v1.x card or no v2 support; continuing without HCS ::
:: SDMMC:   M2: CMD55 APP_CMD (before ACMD41) FAILED — INTERRUPT=0x00018000 PresentState=0x01fb0000 … — STOP ::
:: SDMMC: ORIN-SDMMC-1 recon done at M2 (no identified card / honest stop) ::
```

and `tegra-sd=absent` on the `[vfs] root =` line. A 1.9 GB card is standard-capacity (SDSC), so the CMD8
timeout is the *correct* answer — CMD8 is a v2 command and an SD v1.x card does not implement it. The
failure is the line after it: CMD55 timed out too, with `INTERRUPT=0x00018000` (bit 15 error summary +
bit 16 Command Timeout) and a Present State showing the controller un-inhibited and the card still seated.
Every card this ladder had identified on metal before this boot was CSD v2; the v1.x branch had never run.

**Two defects, both in `identify`, neither a data-path defect.** The v1.x DATA path was already correct and
is unchanged by this fix — ACMD41 with HCS=0 (`0x00ff_8000`), CCS taken from OCR[30], the CSD v1
`C_SIZE`/`C_SIZE_MULT`/`READ_BL_LEN` product, CMD16 SET_BLOCKLEN 512, and `lba * 512` byte addressing in
CMD17. The ladder simply never reached any of it.

1. **No re-idle after the unanswered CMD8.** A card that has just been handed a command it does not
   implement is not obliged to answer the next one. The recovery every mature host applies is to put it
   back in idle before starting over: U-Boot's `sd_send_op_cond()` opens with `mmc_go_idle(mmc)` under the
   comment "Some cards seem to need this". CMD0 is broadcast, needs no response, and costs one command, so
   the fix is unconditional recovery on the v1.x branch rather than a guess about which card is seated. The
   v2 path — which reached ACMD41 on this bench across two rounds of boots — is untouched.
2. **The ACMD41 loop spent none of its own budget.** It declares `ACMD41_TIMEOUT_MS = 1000` for the card to
   leave power-up busy, and then went through `cmd_step_at`, whose `?` ends the ladder. The FIRST
   unanswered CMD55 therefore printed "STOP" and discarded the remaining ~1000 ms, after asking the card
   exactly once. Both commands now go through `cmd_retry`, which witnesses the timeout, resets the CMD/DAT
   lines and returns `false`; only the loop ends the ladder, when the budget expires or after
   `ACMD41_NAK_LIMIT` (8) consecutive unanswered rounds. Its verdict line names the alternatives a reader
   needs (an MMC card answers CMD1, not ACMD41; a 1.8 V-signalling card answers neither at 3.3 V). The
   CMD55/ACMD41 pair is issued under short-circuit `&&`, because ACMD41 is only an *application* command by
   virtue of the CMD55 immediately before it — a CMD41 issued after a lost CMD55 is the reserved standard
   command, not the one intended.

**There was no silent `None`.** The stop was witnessed at every step: `cmd_step_at` prints its `FAILED —
INTERRUPT=… PresentState=… CONTROL0=… CONTROL1=…` line on *every* `Err`, including the rounds whose success
line is suppressed (`verbose` gates only the `ok` line). All twelve `None` sites in `identify` — SRST
self-clear, no card seated, 400 kHz clock never stable, the seven `cmd_step` `?`s, the ACMD41 verdicts, the
CSD refusal, and the 25 MHz raise — print their cause before returning, and did so before this change too.
The audit is recorded here rather than as a code change because the property already held; a future edit
that adds a `None` without a line is what this paragraph exists to make visible.

**Three supporting changes.**

- **`csd_capacity_blocks` is now a pure function at file scope**, outside the `tegra`-gated `mod metal`,
  with `r2_bits` beside it. QEMU models no Tegra234 SDHCI, so the CSD arithmetic is the *only* part of the
  identification ladder that can be gated off metal, and it is also the part where a wrong answer is a
  plausible-looking capacity rather than a visible failure — a v1 CSD read with the v2 formula returns a
  different believable card, not an error. It also now **refuses** a reserved `CSD_STRUCTURE` (2 or 3) and
  an out-of-range `READ_BL_LEN` instead of decoding them with v1 field offsets, and the caller prints the
  raw `CSD_STRUCTURE` and the four response words on refusal: "the driver could not read this card's CSD"
  and "there is no card" are different facts, and only the first was true on that boot.
- **`reset_cmd_dat` verifies SDHCI 3.00 §3.10.1 recovery.** The SRST bits self-clearing says the *host*
  finished resetting; the bus has recovered only when CMD and DAT[3:0] have all returned high. A reset that
  cleared while the card was still driving a line makes the next command's timeout a symptom of the reset
  rather than a fact about the card — a distinction that was unrecoverable from the render12 capture, which
  is why it is now a line: `M2: CMD/DAT reset left the bus NON-IDLE (Present State …)`.
- **The card class is named on its own line**, beside (never replacing) the capacity line the v2 arm has
  always printed: `M2: identified SDSC v1.x card capacity=<N> MiB byte-addressed`.

**The SDCSD fixture** (`csd_capacity_selftest`, `witness`-gated) runs from both census entry points — the
virt witness half and the metal recon head — so an armed metal boot certifies its own arithmetic before it
touches a card, and `UNAOS_SDMMC=1 UNAOS_GICV3=1 ./arroyo test-arm` gates it off metal:

```
:: SDCSD: v1=3905536 v2=124735488 refused=2/2 -> PASS ::
```

Both vectors are built field by field through the same off-by-8 addressing `r2_bits` reads through, so the
fixture exercises the production extractor rather than a second copy of it. The v1 vector
(`READ_BL_LEN=10, C_SIZE=3813, C_SIZE_MULT=7` ⇒ 3905536 blocks, 1907 MiB) is the ordinary 2 GB SDSC
spelling and the class of card that produced this defect. The v2 vector's `C_SIZE=121811` is **back-derived
from a capacity this bench actually measured** (`[sdhc] verify mbr … CSD capacity 124735488 blocks`, Pi 4
capture `~/unaos-bench/capture/pi4-r23s1u/ttyACM0.log`); no capture on this bench has ever printed raw CSD
response words, so the surrounding bits are constructed per the SD Physical Layer spec and only the capacity
field is bench-sourced. Two negative controls ride with the pair — a reserved `CSD_STRUCTURE` and an illegal
`READ_BL_LEN`, both of which must be refused — because a decode that returned a number for every input would
otherwise pass. Go-red proven by mutating the v1 shift (`c_size_mult + 2` → `+ 3`): `v1=7811072 … -> FAIL`,
`test-arm` rc=1; restored and re-run green.

**What the next armed boot should show**, with the same card in the slot — the SDSC branch is
**fixed-unflown**, and only metal can say whether the re-idle is what that card wanted:

```
:: SDCSD: v1=3905536 v2=124735488 refused=2/2 -> PASS ::
:: SDMMC:   M2: CMD8 no response (INTERRUPT=0x00018000) — SD v1.x card or no v2 support; continuing without HCS ::
:: SDMMC:   M2: SD v1.x recovery — re-idling before ACMD41 (a card that has just been handed a command it does not implement need not answer the next one) ::
:: SDMMC:   M2: CMD0 GO_IDLE (v1.x re-idle) ok ::
:: SDMMC:   M2: CMD55 APP_CMD (before ACMD41) ok ::
:: SDMMC:   M2: ACMD41 power-up complete in … round(s) — OCR 0x……… (CCS=0) ::
:: SDMMC:   M2: capacity 3905536 blocks (1907 MiB, CSD v1), addressing byte (SDSC), legacy ::
:: SDMMC:   M2: identified SDSC v1.x card capacity=1907 MiB byte-addressed ::
:: SDMMC: ORIN-SDMMC-1 DONE — microSD censused: … (READ-ONLY; no card write) ::
[vfs] volume mounted /volumes/UNAOS-DATA source=tegra-sd rw=no ::
```

with `tegra-sd=present` on the `[vfs] root =` line. **The stranger card is HOMESOIL's business, not this
driver's, and HOMESOIL does mount it** — read-only, at `/volumes/<its own label>`, with its posture sampled
from the backend being mounted (`fs/bootdisk.rs::bind`). It is never a root candidate and never written:
`BlockSource::SdMmc` is write-vetoed in every cfg. If the re-idle is not enough, the retry loop's verdict
line now says how many of how many rounds went unanswered, which is the datum the next arc needs.

#### ORIN-SDMMC-2 — the write path behind the paranoia ladder (`UNAOS_SDMMC_ARM`, a SEPARATE arm on top of `UNAOS_SDMMC`)

**Double-gating (the seated card is sacred).** The write path is gated on a **second, separate** explicit arm
on top of the `sdmmc` recon feature: a `sdmmc_arm` cargo feature (which `requires` `sdmmc`), wired to
`UNAOS_SDMMC_ARM=1`. A card write happens only when BOTH are present — the recon knob (`UNAOS_SDMMC=1`) alone
never writes the card. **Every line of the write path is `sdmmc_arm`-gated**, so a plain `UNAOS_SDMMC=1` build
is byte-identical in behavior to the merged ORIN-SDMMC-1 recon: the unarmed kernel contains **zero** SDMMC-2 /
`ladder` strings (the whole-file binary hash differs only in Cargo's feature-fingerprint metadata, which the
compiler embeds in symbol hashes once the feature exists — the active code is unchanged).

**The paranoia ladder** (announced-before-issue, bounded, RESTORE-by-construction). After the read census
(M1–M3), when armed, the driver runs seven verified steps against the SEATED card:
1. **re-run the rung-1 read census** (sector 0) and confirm it is byte-stable since the census read;
2. **pick the SCRATCH REGION** — the card's **last block** (LBA `capacity-1`), **only if sector 0 shows no
   GPT**. This is the scratch-region rule: a GPT **backup** header lives in the card's last LBA, exactly where
   the scratch region sits, so **with GPT present the ladder REFUSES all scratch writes this arc** and says so
   honestly (`write ladder REFUSED (GPT present …)`). Without GPT there is no end-of-device structure to
   endanger, and the write is stashed-then-restored regardless, so a power loss mid-ladder can only corrupt an
   end-of-device block that held no partition/backup structure — the justification for the rule;
3. **read + stash** the scratch block's current contents;
4. **single-block CMD24 WRITE** of a stamped pattern (ASCII marker + LBA + a byte-position sweep);
5. **read-back + byte-compare** against the pattern (the write verified);
6. **RESTORE** the stashed original;
7. **read-back + byte-compare** the restoration.

`:: SDMMC: write ladder — write/verify/restore/verify => PASS ::` is emitted **only if every step verified**.
Any mismatch is a **distinct `ladder FAIL step N (…)` line naming the step**. If a write may have landed
(steps 4/5), an **emergency restore** of the stash runs; and if a restore step (6/7) or the emergency restore
**cannot be verified**, the driver **dumps the stashed original as 32 `stash[0xNN]:` hex rows** so the data is
never silently lost. The CMD24 primitive is the driver's **only** card-write, reachable only from the ladder,
only under `sdmmc_arm`, only against a stashed scratch block; it waits for transfer-complete **and** DAT0-busy
release so a following read never races the card's internal programming. Multi-block (CMD25/CMD18) is not used
this arc — the witness is single-block only.

**Virt witness (armed):** on a `sdmmc_arm` build without `tegra`, one extra honest metal-only line (zero MMIO)
records the ladder is compiled-present but has no Tegra234 SDMMC to write. Bench runbook (both rungs):
`scripts/orin-sdmmc1-bench.md`. Landing: `review/unaos-orin-sdmmc2-LANDING.md`.

#### ORIN-INSTALL-1 — the first real installer flow (`UNAOS_INSTALL_TARGET_SD`, the THIRD destructive gate)

**What it is.** The installer line's rung-3 wired to silicon: boot from the USB stick and install UnaOS onto
the SEATED microSD *from inside UnaOS*. It drives the arch-neutral installer **engine** (`crate::install` —
the GPT writer + FAT32 formatter + sha extent-verify proven pre-silicon by `UNAOS_INSTALLDEMO`, see
`docs/dev/OS/10_INSTALL/installer_engine.md`) over a new `InstallTarget` that speaks the rung-2 armed SD write
path. The SD-specific glue lives in `arch/aarch64/sdmmc_tegra.rs` (`SdInstallTarget` + `install_to_sd`); the
engine's verified write/verify semantics are **untouched** — this arc only supplies the block target, a
metadata-zeroing pass, and the destructive announcement.

**The three-gate escalation ladder.** A real install is the most destructive act in the tree, so it stands
behind three independent gates (each a separate cargo feature / knob), and even fully gated it announces
before it writes:

| gate | feature / knob | meaning |
|---|---|---|
| 1 | `sdmmc` / `UNAOS_SDMMC` | the controller is up and the card **census succeeded** (we hold a `Card`) |
| 2 | `sdmmc_arm` / `UNAOS_SDMMC_ARM` | the rung-2 armed CMD24 write path is compiled in |
| 3 | `install_target` / `UNAOS_INSTALL_TARGET_SD` | the explicit **destructive-confirmation** gate (this arc a knob; on metal the future UX asks the operator) |

Under gate 3 the flow prints **exactly what it is about to destroy** — the sector-0 classification, the card's
capacity, and its **CID identity** (re-decoded from the retained CMD2 response) — *before* the first write.

**Non-blank cards (do-it-right beyond the demo's blank-only law).** The engine's `blank_check` refuses a
non-blank scratch disk; an *installer* must instead handle a card that already carries a partition table. It
does **not** refuse — it announces, then re-establishes the FAT formatter's blank-precondition by zeroing
**exactly** the ESP metadata region (`fat32::blank_region_sectors` = reserved + both FAT copies; no more — the
data area's free clusters may hold stale bytes harmlessly — and no less — a stale FAT entry would forge an
allocation). The GPT writer overwrites its own structures, so it needs no pre-zero.

**The flow** (each step a serial line; any engine error is a single named `FAIL`):
GPT (protective MBR + primary/backup + ESP + data, parse-back verified) → zero the ESP metadata region →
FAT32 format the ESP → copy the payload → **sha extent-verify** (re-read every written extent off the card) →
`ORIN-INSTALL-1 SD install — gpt+zero+fat32+copy verify => PASS`.

**The payload (M2), answered honestly.** The installer's intended v1 payload is the *running system's own boot
volume* (the seed's clone-thyself design). But `install_to_sd` runs at the **pre-JB2b-takeover EL2 census
site** (`sdmmc_census`, `main.rs` before the xHCI takeover), where the USB boot stick is **not yet enumerated
as a block device** (`drivers::block::info()` is `None`), so self-read is unreachable this arc. Rather than
fake a clone, v1 writes a small **generated marker payload** (`UNAOS.IMG`) that the in-tree FAT reader can
find, and the **self-clone is flagged as the named follow-up (INSTALL-2)**. (The in-tree `fs::fat::mount()`
interop self-check the x86 witness runs is likewise skipped here — `mount()` reads the USB block layer, not
this armed SD target; the by-content SD extent-verify is the proof.)

**Transfer primitives.** INSTALL-1/2 looped the proven rung-2 single-block CMD24/CMD17 primitives; ORIN-SDMMC-3
(below) adds bounded multi-block CMD25/CMD18 that `SdInstallTarget` now uses for whole-file writes, with the
single-block path retained as the 1-block/metadata fallback. The bounded metadata-zero pass (~2064 sectors for
a 64 MiB ESP) rides the same multi-sector path.

**Byte-identity.** Every installer line — including the `cid` field added to `Card` — is `install_target`-gated,
so an `sdmmc_arm`-without-`install_target` build is byte-identical in behavior to the merged rung-2 ladder
(**string-identity evidence: the tegra `sdmmc_arm` binary contains zero `ORIN-INSTALL` / `ABOUT TO DESTROY`
strings; the `install_target` binary contains them**).

**Virt witness (third gate):** on an `install_target` build without `tegra`, one honest metal-only line (zero
MMIO) records the flow is compiled-present but has no Tegra234 SDMMC to install onto. The full flow's **first
execution is the attended Orin sitting** (runbook `scripts/orin-sdmmc1-bench.md`, install leg). Landing:
`review/unaos-install1-LANDING.md`.

#### ORIN-INSTALL-2 — the self-clone: the installer copies the running system's real boot payload (`UNAOS_INSTALL_TARGET_SD`)

**What it is.** INSTALL-1's payload was honest but synthetic — a generated `UNAOS.IMG` marker, because at its
pre-JB2b census site the USB boot stick was not yet a block device. INSTALL-2 completes the clone-thyself
design: the installer reads the **running system's own boot payload off the USB stick's ESP** and mirrors it
onto the freshly-formatted microSD ESP, every copied file sha-extent-verified. Same three-gate ladder, same
about-to-destroy announcement, same engine — this arc adds the reposition, the real payload read, and the
engine's multi-file/multi-cluster/subdirectory writer.

**The position adjudication (the named blocker, resolved).** The install act is **split in two**. The
read-only `sdmmc_census` still runs at the pre-JB2b EL2 site (`main.rs` ~1396) and now **stashes** the card
identity (`base` + `Card` + `sector 0`) into `PENDING_INSTALL` instead of installing. The **destructive
install is deferred** to `sdmmc_install_from_usb`, called from the boot sequence **immediately after the JB2b
pump window** (`main.rs`, just after the `if xusb_alive { … }` block, ~line 1522) — the earliest position
where all three constraints hold:
- **(a) the stick is readable** — the JB2b pump's `service_storage` publishes `drivers::block::BLOCK_DEVICE`
  in its settle window, so `drivers::block::info()` is now `Some` (the tegra build is not `baremetal`, so
  `drivers::block` routes to the xHCI USB-MSC path, never the Pi `emmc2` SD backend — no backend conflict with
  the directly-driven `SdInstallTarget`);
- **(b) the SDMMC MMIO is still usable** — the census mapped the controller window (GiB-0 Device-nGnRE), which
  persists; and the core is **still at EL2** here (the JM6 drop is further down), so the SD path's bounded
  `hlt()` waits still have the JM4 timer as their wake source;
- **(c) nothing later is perturbed** — the JD2 console shell reads `drivers::block` (the USB stick), not the SD;
  the SMP wake touches neither. The microSD is repartitioned in isolation.

If the census never identified a card, or the stick did not enumerate (`drivers::block::info()` is `None` —
no self to clone), the deferred site prints an honest SKIP and does nothing destructive.

**The payload = the real thing.** `install_flow` mounts the USB stick through the in-tree FAT reader
(`fs::fat::mount()`, which reads `drivers::block`) and **walks its whole boot tree**, mirroring it onto the SD
ESP: the esp-jetson layout is `/EFI/BOOT/BOOTAA64.EFI` + `/kernel.elf`, so the copy recreates the `EFI/` and
`EFI/BOOT/` subdirectories (with well-formed `.`/`..`) and both files — nothing hardcoded; whatever the stick
carries is enumerated and cloned. Each file is read whole (bounded by a 32 MiB per-file cap against the 48 MiB
heap), its clusters allocated and written, and its record kept for verify.

**The engine extension (the flagged single-FAT-sector bound, lifted).** INSTALL-1's `write_payload_file`
required the whole file chain to fit in **FAT sector 0** (≤125 clusters ≈ 64 KiB) — far too small for a real
`kernel.elf`. INSTALL-2 adds, **additively**, a `TreeWriter` to `install/fat32.rs` (the x86 witness's
`write_payload_file` is untouched): a running free-cluster cursor, a `set_fat_run` that RMWs **every FAT
sector a run touches, in both FAT copies** (multi-MB files link correctly), and directory clusters built
**wholly in memory** then written once (so a stale data cluster on a non-blank card never leaks bytes into a
directory). INSTALL-2 assumed each directory fit one cluster (the boot tree does); ORIN-SDMMC-3 (below) lifts
that to multi-cluster directories. Same verify discipline downstream: every file is re-read off the card and
SHA-checked through the engine's own `verify_extents`.

**The flow** (each step a serial line; any engine/read error is a single named `FAIL`):
UnaFS `SIZING-GATE-1` (pre-GPT, whole-card upper bound) → GPT (parse-back verified) → zero the ESP metadata
region → FAT32 format → **UnaFS `SIZING-GATE-2` + format partition 2 as a native UnaFS volume + mount it back**
→ **mount the USB stick + clone its boot tree file-by-file** → **per-file `sha256=… VERIFIED`** manifest (the
real manifest replacing INSTALL-1's single `UNAOS.IMG`) → `ORIN-INSTALL-2 SD install —
gpt+zero+fat32+clone(N files)+unafs verify => PASS — p1 UNAOS-ESP = FAT32 (N files sha-verified) ·
p2 UNAOS-DATA = UnaFS v5 (131072 blk / 512 MiB, mounted back off the card)`.

**TEGRA-UNAFS-FMT — the second volume is no longer raw.** INSTALL-2 carved `UNAOS-DATA` and never populated
it. Partition 2 is now formatted as a **native UnaFS volume** through a private `unafs::storage::BlockDevice`
adapter (`SdUnafsDevice`) over `SdInstallTarget`'s already-armed CMD24/CMD25 primitives — never registered as a
`drivers::block` backend, so `drivers::block::write_block_tegra_sd`'s unconditional refusal is untouched and the
card's only write door is still the `sdmmc` → `sdmmc_arm` → `install_target` ladder. All of it is
`install_target`-gated, so the byte-identity claim above is unchanged.

- **Cap: 512 MiB = 131,072 blocks**, applied at the adapter's `block_count`, not by carving a third GPT entry
  (`install/gpt.rs` is a shared file). The partition keeps its full span; the volume inside it is smaller, and
  `UnaFS::mount` sizes its refcount map from the **superblock**, so a capped volume inside a larger partition
  mounts correctly. Three reasons for that number: the map costs 8 B per 4096 B block against a 48 MiB aarch64
  heap (full-span on the bench card = 1.24× the whole heap; at the cap = 1 MiB = 2.0 %); the ORIN-UNAFS-ROOT
  rung-4 probe-mount is gated on `sdmmc`, **not** `install_target`, so it re-reads every refmap leaf on every
  sdmmc boot through `BlockAdapter` — 8 single-sector CMD17s per 4096 B block — which is ~1,000 polled reads at
  512 MiB versus ~8,200 at 4 GiB; and 131,072 ≤ `MAX_BLOCK_COUNT_ONE_LEVEL` (524,288), so the map stays
  **single-level** rather than putting the v5 two-level index-of-indexes on metal for the first time on the boot
  path. A `const` assertion in `sdmmc_tegra.rs` holds the single-level property structurally.
- **The sizing gates are an ORDERING guarantee, not a proof.** `SIZING-GATE-1` runs on the whole-card capacity
  before the first byte of the GPT, so an over-large geometry is refused while the card is still exactly as it
  was found; `SIZING-GATE-2` runs on the real p2 span and returns the volume's `block_count`. Neither proves
  the format cannot fail for heap reasons: the comparison is against total `allocator::HEAP_SIZE`, never free
  heap, and `RefMap::try_new` needs two contiguous multi-MiB runs out of a `linked_list_allocator::Heap`. A
  format-time heap failure fails the install, closed, on its own named line. At the current cap the refusal
  branch is unreachable by arithmetic (1,048,576 B against a 12,582,900 B limit) and is kept as the
  future-proofing bound that makes raising either the cap or the heap size fail loudly.
- **The proof is a mount.** After the format, the step re-reads the static superblock for a precise diagnostic
  and then calls `UnaFS::mount` on a fresh handle over the same span: that reads and bound-validates the root
  record, the imap index and leaves, the refmap index and all 128 refmap leaves, and rebuilds the refcount map
  from what is on the card; `ls(ROOT_INODE_ID)` then walks the root directory through that reconstructed state.
  Re-reading the superblock and root record alone touches 2 of the ~139 blocks the format wrote and cannot
  carry the claim. The mount is read-only by construction — a fresh volume's reclaim queue is empty, so
  `reclaim_drain` returns without committing — and costs the same 1 MiB the format released one statement
  earlier. Terminator `=> UNAFS-VERIFIED ::`, distinct from the per-file `=> VERIFIED ::`.
- **Floor: 12 blocks.** A p2 span below it is an honest SKIP (the install continues and still ends `=> PASS`,
  with `p2 UNAOS-DATA = NO NATIVE VOLUME` in the verdict), not a failure. 12 is measured against this build:
  1–2 blocks fail `Superblock::validate` ("volume too small"), 3–11 fail the format commit with `NoSpace`. It
  matters because `install/gpt.rs` can emit a **1-sector** data partition — a card of exactly 133,154 sectors
  gives `last_usable = 133,120`, a full 64 MiB ESP at 2048..133,119, and a 1 MiB-aligned data start of 133,120,
  i.e. `data_first == data_last` — which is 0 whole blocks, and would otherwise reach
  `Superblock::new(0).validate()` and fail an install that previously succeeded.

**Byte-identity.** Every INSTALL-2 line — including the `Card` `Clone`/`Copy` derive and the stash — is
`install_target`-gated (`fat32.rs`'s additions live in the `install` module, itself compiled only under
`installdemo`/`install_target`), so an `sdmmc_arm`-without-`install_target` build is byte-identical to the
merged rung-2 ladder (**string-identity: the `sdmmc_arm` jetson binary contains zero `ORIN-INSTALL` strings
and rebuilds byte-for-byte; the `install_target` binary contains them**).

**Virt witness:** unchanged in shape — one honest metal-only line (no Tegra234 SDMMC in QEMU). The full
self-clone's **first execution is the attended Orin sitting** (runbook `scripts/orin-sdmmc1-bench.md`, install
leg). Landing: `review/unaos-install2-LANDING.md`.

#### ORIN-SDMMC-3 — multi-block SD transfers + multi-cluster directories (the INSTALL-2 perf/size follow-ups)

**What it is.** INSTALL-2 flagged two follow-ups: single-block-only SD transfers (a multi-MB `kernel.elf` is
thousands of CMD24s) and single-cluster directories (a directory of >16 entries hit an honest `NoSpace`).
ORIN-SDMMC-3 closes both. Both are `install_target`-gated (⇒ `sdmmc_arm` ⇒ `sdmmc`), so a plain
`sdmmc`/`sdmmc_arm` build is byte-for-byte identical to the merged recon/ladder.

**Multi-block CMD18/CMD25 (the SDHCI multi-block model).** Two new primitives in `sdmmc_tegra.rs` move a run
of contiguous blocks in one command: `BLKSIZECNT` carries the block count in `[31:16]`, the Transfer-Mode
field (`CMDTM[15:0]`) sets Block-Count-Enable + Multi-Block-Select, and **completion uses auto-CMD12** — the
host controller issues `STOP_TRANSMISSION` itself at the counted transfer's end. Auto-CMD12 was chosen over an
explicit CMD12 so there is no second command round-trip and no separate CMD12 error path; normal
transfer-complete (`INT_DATA_DONE`) still fires. `read_blocks_at` (CMD18 READ_MULTIPLE) is available on the
read side; `write_blocks_at` (CMD25 WRITE_MULTIPLE) is the armed multi-block card-write. `SdInstallTarget`'s
`read_sectors`/`write_sectors` loop a **bounded 64-block (32 KiB) chunk** and drop to the retained single-block
CMD17/CMD24 primitive for a 1-block tail (so the 512-byte FAT-metadata path stays single-block, a whole-file
write rides multi-block). The **rung-2 witness ladder is untouched — still single-block CMD24** — so its
metal-verified semantics do not shift.

`TreeWriter::write_file` now writes each file's contiguous data chain in **one multi-sector `write_sectors`
call** (recording per-cluster extents unchanged for verify granularity), so a real `kernel.elf` copies as a
handful of CMD25 bursts instead of one CMD24 per 512 bytes.

**Multi-cluster directories (the >16-entry bound, lifted).** `TreeWriter` gains `alloc_dir_clusters`,
`write_dir_image`, and `reserve_root`; a new `dir_clusters_for_slots` sizes a directory's cluster chain from
its entry count. A directory's image is built **wholly in memory across its whole (contiguous) cluster chain**
then written once — the same no-stale-byte discipline, now spanning >1 cluster. `copy_dir` sizes each
directory (root included, via `reserve_root` before any file allocation so cluster 2's chain stays contiguous)
up front from the source entry count. `NoSpace` now means the *volume* is genuinely full, not a 16-entry
directory. `put_dir_entry` operates on a `&mut [u8]` slice (the whole image) rather than a single 512-byte
cluster.

**Witness (x86 `installdemo`).** `run_demo_inner` gains a final step: it re-establishes the blank-precondition,
re-formats, and builds a tree whose `SUB/` directory holds **20 files (22 slots → 2 clusters)** through the
`TreeWriter`, then the in-tree FAT reader mounts the volume, follows `SUB/`'s cluster chain, and re-reads +
SHA-verifies every file — a genuine multi-cluster directory read on the same engine the SD installer uses:
`:: INSTALL: multi-cluster dir — SUB/ 20 entries across 2 clusters, all re-read + sha-verified (dirs=1) => PASS ::`.

**Byte-identity.** The multi-block primitives and their strings are `install_target`-gated; string-identity
evidence: the tegra `sdmmc_arm` binary contains **zero** `ORIN-SDMMC-3` / `mb: CMD18` / `mb: CMD25` strings and
**rebuilds byte-for-byte identical**; the `install_target` binary contains them. Metal exercise of the
multi-block SD path is part of the attended Orin sitting (QEMU models no Tegra234 SDMMC). Landing:
`review/unaos-orin-sdmmc3-LANDING.md`.

#### ORIN-SDMMC-4 / SDARG — the card ARGUMENT is built checked, and a sector the card cannot express is REFUSED (ledger A57)

**The defect.** Every data command in `sdmmc_tegra.rs` — CMD17, CMD18, CMD24, CMD25 — carries one 32-bit
argument whose UNITS depend on the card: sectors on a block-addressed (SDHC/SDXC) card, **bytes** on a
byte-addressed (SDSC) one. **Six** sites built it. Four built it as `(lba * 512) as u32`, which does not fail
when the byte offset leaves 32 bits — it **wraps**. LBA 8,388,608 is exactly 4 GiB; times 512 that is 2^32,
and `as u32` makes it **0**. The controller is then handed sector 0: a read returns the boot sector as if it
were the sector asked for, and a write overwrites the boot sector, with no error at any layer. The sites were
`read_block_at` (CMD17, `sdmmc_arm`), `write_block_at` (CMD24, `sdmmc_arm`), `read_blocks_at` (CMD18,
`install_target`) and `write_blocks_at` (CMD25, `install_target`). The other two — `read_block_ro` (the unarmed
CMD17 the block layer consumes) and `write_block_probe` (CMD24, the `sdmmcwrite` gap-#3 probe at the file
tail) — already did it **checked**: the correct shape was present in the same file, twice, and had simply not
been propagated. Two identical correct copies is the same defect one step earlier, since a seventh caller
would have had three shapes to copy from.

**The fix.** One definition: `sd_block_arg(block_addressing, lba) -> Option<u32>`, at FILE scope beside the
CSD decode and for the same reason (`mod metal` is `tegra`-gated; this is not, so QEMU can execute it). It is
`read_block_ro`'s expression verbatim — `lba > u32::MAX` refuses the block-addressed arm, `lba.checked_mul(512)`
with a `<= u32::MAX` bound refuses the byte-addressed one — and **all six** sites now call it (the probe's
own refusal string is unchanged, so its wire shape does not move). **A refusal is
never silent:** each site prints its own `REFUSED — not addressable on this card (A57)` line naming the
command and the LBA, so an operator sees a stop rather than wrong data. The counted forms (CMD18/CMD25)
address the FIRST sector of the run, so a refusal at the head refuses the whole run.

**The fixture, and why it runs on `virt`.** `sd_block_arg_selftest` (`witness`-gated, `:: SDARG: … ::`, one
uncounted line, no MMIO / allocation / card) is the sibling of `csd_capacity_selftest` and runs from the same
two places: the `not(tegra)` census witness (QEMU virt) and the metal census, so an armed metal boot certifies
its addressing arithmetic **before** the first CMD17 rather than after a wrong sector comes back. Two positive
vectors are each the LAST value their arm can express (`byte-last` LBA 8,388,607 ⇒ `0xffff_fe00`; `blk-last`
LBA 4,294,967,295 ⇒ `0xffff_ffff`), because an off-by-one at the ceiling is precisely this defect class. Four
negative controls carry the fixture: 4 GiB byte-addressed, one past it, a `u64` that overflows the multiply
outright, and 2^32 block-addressed — without them a builder that returned a number for every input would pass.
The wrap is **shown**, not merely refused: `wrapto=0x00000000` is what the old expression would have handed
the controller for the 4 GiB case, computed in the fixture with an explicit `wrapping_mul`, so the number on
the wire is the defect itself rather than a claim about it. Wire shape:

```
:: SDARG: byte-last=0xfffffe00 blk-last=0xffffffff refused=4/4 wrapto=0x00000000 -> PASS ::
```

**Scope, said plainly.** QEMU models no Tegra234 SDHCI, so nothing else in this file is runtime-testable off
metal; the ARGUMENT MATH is, and that is the whole of what `UNAOS_SDMMC=1 UNAOS_GICV3=1 ./arroyo test-arm`
proves here. Go-red is by mutation of the production builder (restore the wrapping expression → `refused`
drops → `-> FAIL`, which mbench's `DEFAULT_FORBIDS` reds). No flown boot has executed the wrapping branch —
the bench's SS32G is SDHC and the SD02G is 2 GB, both under the ceiling — so this is a code-read fix and the
row is ticked as such, never as flown.

#### ORIN-SDMMC-5 / SDWRITE — the block layer ADMITS an ordinary write to the card (`sdwrite`, DEFAULT ON; ledger A60)

**What was there before, and why it was not a stub.** `drivers/block.rs::write_block_tegra_sd` returned
`BlockError::NotReady` **unconditionally, in every cfg**, with a one-shot witness naming the reason: the card's
only writer was the `sdmmc_arm` paranoia ladder (ORIN-SDMMC-2) and the `install_target` flow above it, each of
which stashes, writes, verifies and restores under its own gates, and publishing the card as a readable block
backend must not become a fourth door past them. That refusal was correct for what it guarded. What it also
did was make a writable `/` on a slot-booted Orin impossible — R51's "home folder" and LOGIN M2 both need one.

**Where the veto actually lived, which is the finding ledger A60 was opened for.** `fs/fat.rs`'s
`BlockSource::SdMmc` write-veto arm and `fs/bootdisk.rs`'s `rw=` witness both *reported* that refusal; neither
was it. Lifting the `fat.rs` arm alone — the shape the first SDWRITE brief asked for — would have printed
`[vfs] root mount / = native unafs volume source=tegra-sd rw=yes` over a path that could not write one byte,
and broken `write_veto`'s own stated contract ("a `None` cannot admit a write the block layer would refuse").
The chain, entry point to medium: `fs/vfs.rs` `NativeBackend` → `fs::unafs::with_unafs` → `UnaFS` →
`BlockAdapter` → `SdSectorDevice::write_sector` → `unafs::handle_write` → `block::write_block_tegra_sd`.

**The lift.** One feature, `sdwrite`, **DEFAULT ON** (`unaos/arroyo` composes it; `UNAOS_NOSDWRITE=1` removes
it), and five sites, each the same answer forwarded rather than restated:

| site | knob ON | knob OFF |
| --- | --- | --- |
| `block::write_block_tegra_sd` / `write_blocks_tegra_sd` | route to `tegra_sd_write_through` / `…_blocks_through` | the pre-A60 refusal, verbatim |
| `block::register_tegra_sd` publish line | `… sectors (read-write — the block layer admits ordinary writes; SDWRITE)` | `… sectors (read-only)` |
| `fat::BlockSource::SdMmc::write_veto` | forwards `block::tegra_sd_writes_admitted()` | `Some(TEGRA_SD_VETO)` |
| `vfs::NativeBackend::write_veto` | forwards `block::native_mount_write_veto()` | `None` |
| `bootdisk::bind_root` native arm | `native_root_mount` samples the BACKEND it mounts | samples `BlockSource::write_veto()` |

**The primitive.** `metal::tegra_sd_write_block_512` → `write_block_rw`, the **unarmed twin of
`read_block_ro`**: polled single-block CMD24, host→card, the same bounded waits and W1C discipline as the read,
plus the DAT0 busy wait a read does not need (the card holds DAT0 low while it programs, and a read-back that
raced it would return the OLD block). It is appended at the END of `mod metal` and exported on the
line-neutral `:360` line, so no `core::panic::Location` in the file moves. It is deliberately **not**
`write_block_at` un-gated: that function lives inside the `sdmmc_arm` region and editing the armed ladder for
an unarmed consumer is what that section's law forbids. The duplication is the price of leaving the ladder
alone, and it is named rather than hidden — as the read side already says for `read_block_ro`. Both go through
`sd_block_arg` (ORIN-SDMMC-4), so a sector the card cannot express is refused, never wrapped.

**What this does NOT open.** The ladder and the installer keep their gates and their scratch-and-restore
discipline; this path writes only the sector a **filesystem** named, which is the layer that decided,
journaled and authorized it. Nothing about the Pi's FRGUARD `default_writable` posture changes, and `sdwrite`
is not in `kernel8()`'s `K8_FEATS`.

**Testable without the controller, and only that far.** No QEMU machine models the Tegra234 SDHCI, so neither
the CMD24 nor the card is reachable off metal — but the REPORT is, and the report is what A60 was about. Leg 8
(`fs::bootdisk::sdwrite_posture_selftest`, `witness` + `sdwrite`) runs on `virt` and on x86 and asserts three
things: the `rw=` mapping driven both ways, that the FAT-layer veto and the block-layer posture agree for
**every** source in `fat::ALL_SOURCES`, and — on a build that has the card handle — that the `SdMmc` arm
matches `cfg!(feature = "sdwrite")` in both directions. Wire shape:

```
:: SDWRITE-POSTURE: posture=on map=yes/no sources global=rw usb=rw usb1=rw usb2=rw usb3=rw card=absent (no QEMU machine models Tegra SDHCI — this leg tests the REPORT, never the medium) :: PASS ::
```

**The metal fixture** (`UNAOS_SDWRITE=1` → the `sdwritefx` feature, DEFAULT OFF, a separate feature because
`sdwrite` itself is default-on and a knob that armed it would arm nothing). On the root `fs::bootdisk::bind`
has just bound it creates `/SDWRITE.TXT`, writes one 512-byte stamped block, reads it back, deletes it, and
confirms it no longer resolves:

```
:: SDWRITE: root=tegra-sd wrote=1 readback=match deleted=1 -> PASS ::
```

A failure names the step (`step=create|write|readback|delete|veto`). **Card safety:** the fixture names exactly
one path and never touches `/boot`, `/apps` or any other file; it addresses no LBA itself. The only other bytes
that change on the medium are the filesystem metadata a create-plus-delete of one file necessarily rewrites.
Any write outside that is a defect in this code, not a fact about the card.

**Byte identity.** Every edit outside the two tail sections is line-for-line in place, so the knob-off images
do not move: `./arroyo knoboff sdwrite <baseline>` is the measurement, and the OFF polarity is type-checked by
every pre-existing `arm-tegra-*` leg while the SHIPPED (ON) polarity is type-checked by
`arm-tegra-sdwrite` (witness-free, the `esp-jetson` set), `arm-tegra-sdwritefx` and `arm-virt-sdwrite`.


## AARCH64-VNET — virtio-net-mmio driver + smoltcp bind on QEMU `virt` (`UNAOS_VNET`, knob-gated)

**Purpose: a pre-metal, QEMU-testable proof of the aarch64 smoltcp seam that ORIN-NET-4 built.** NET-4's
RTL8168 driver (`arch/aarch64/rtl8168_tegra.rs`) is `tegra`-gated because QEMU models no Tegra234 root
complex, so its ring → `smoltcp::phy::Device` → `Interface` → ICMP path was only ever *compile*-tested off
metal (a `net4`/virt build prints one honest witness line and does no MMIO). AARCH64-VNET exercises the
**identical seam shape** against a device QEMU *does* model — a `virtio-net-device` on the `virt` machine's
virtio-mmio bus — driven end-to-end with **real packets** over QEMU user-mode networking (slirp). It is the
confidence, before the Orin sitting, that the ring mechanics and the smoltcp adapter are correct. It does
**not** touch NET-4's code or behaviour; it is a parallel, self-contained aarch64 net module
(`arch/aarch64/virtio_net.rs`).

**Relationship to NET-4.** Same invariants, different transport:

| | ORIN-NET-4 (`rtl8168_tegra.rs`) | AARCH64-VNET (`virtio_net.rs`) |
|---|---|---|
| device | Realtek RTL8168/8111 (PCIe, Tegra234 RC) | virtio-net (virtio-mmio, QEMU `virt`) |
| discovery | DTB walk → PS-widened ECAM → config claim | fixed virtio-mmio window scan (`0x0a00_0000`, ×32) |
| rings | RTL8168 C+ descriptor rings | legacy split virtqueues (RX q0 / TX q1) |
| DMA | identity map (`mmu_tegra`), SMMU-bypass *unknown* | identity map (virt EL2/EL1), **no SMMU** (unmediated) |
| smoltcp | `phy::Device` + `Interface` + ICMP, poll | *same shape*, + a live ICMP-echo witness |
| QEMU | metal-only (no RC modelled) | **runs, end-to-end, with slirp packets** |

The "same shape" is now literally shared code: every driver — both aarch64 nets and the x86 e1000e — binds over **`crate::net_phy`** — see **§NET-PHY**. VNET implements `RawNic` for its `VNET_DEVICE` registry.

**Transport: LEGACY virtio-mmio (QEMU's default).** QEMU's `virtio-mmio` bus defaults to
`force-legacy=true`, so the 32 transports (base `0x0a00_0000`, stride `0x200`, in the low-1-GiB Device
window both the EL2 firmware map and the JC3 EL1 drop cover) present the **version-1 / legacy** interface: a
single `QueuePFN` register + `GuestPageSize`, the legacy split-virtqueue layout, and a fixed 10-byte
`virtio_net_hdr` (no `num_buffers` — `MRG_RXBUF` is *not* negotiated). The driver reads the `Version`
register and reports it; a version-2 (modern) transport is reported and skipped honestly rather than
mis-driven.

**Feature negotiation (minimal).** Of the offered device features (`0x39bf8064` on QEMU 11) the driver
accepts **only `VIRTIO_NET_F_MAC` (bit 5, `0x20`)** — enough to read the station MAC from config space — and
nothing else: no checksum/GSO offload, no mergeable RX buffers. That keeps the header 10 bytes and the
datapath a plain copy.

**Bring-up sequence.** Scan for a live virtio-net transport (magic `virt`, device-id 1); status handshake
reset → ACKNOWLEDGE → DRIVER; negotiate features; set `GuestPageSize = 4096`; set up the RX/TX virtqueues
(`QueueSel`/`QueueNum`/`QueueAlign`/`QueuePFN = region >> 12`, each ring a page-aligned `alloc_zeroed`
region whose identity-physical base is the device's DMA target); pre-post every RX descriptor
(device-writable, full buffer); read the MAC; set DRIVER_OK. Then bind a `smoltcp::phy::Device` over the
rings (the NET-4 / e1000 adapter shape) and drive an ICMP echo to the slirp gateway.

**Where it runs.** On the QEMU `virt` **GICv3** path, at EL2 *before* the JC3 EL2→EL1 drop — the heap is up
and the virtio-mmio window is mapped. The bounded ICMP-ping witness (≤ `PUMP_ITERS` poll iterations,
non-hanging) completes synchronously, then CAPSTONE runs unchanged. Static bring-up addressing is the slirp
subnet: guest `10.0.2.15/24`, gateway `10.0.2.2` (slirp answers ARP + ICMP for it; no DHCP needed).

**Witness (self-checking):**

```
:: AARCH64 VNET: virtio-net-mmio bring-up (QEMU virt, legacy transport) ::
:: AARCH64 VNET:   found virtio-net at slot 31 (0xa003e00) version 1 ::
:: AARCH64 VNET:   device features 0x39bf8064; accepted 0x00000020 (F_MAC=yes) ::
:: AARCH64 VNET:   virtio-net up: station MAC 52:54:00:12:34:56, RX/TX virtqueues armed (16 desc each) ::
:: AARCH64 VNET: ping 10.0.2.2 RTT 4374 us (4/4 sent, 4/4 replies) => PASS ::
:: AARCH64 VNET: AARCH64-VNET DONE — virtio-net driver up + smoltcp bound ::
```

**How to run.** `UNAOS_VNET=1 UNAOS_GICV3=1 ./arroyo test-arm`. The knob adds both the `vnet` kernel feature
and the QEMU `-netdev user,id=unet -device virtio-net-device,netdev=unet` args (arroyo `VNET_ARG`).

**Gates green:** `./arroyo check` both arches × {default, `UNAOS_VNET=1`}; knob-off `./arroyo test-arm`
MISSION SUCCESS + `UNAOS_GICV3=1 ./arroyo test-arm` CAPSTONE 6/6 + priority+aging PASS + VUG-HONESTY PASS
(unregressed); knob-on `UNAOS_VNET=1 UNAOS_GICV3=1 ./arroyo test-arm` fires the `AARCH64 VNET … => PASS`
witness (4/4 slirp replies) **and** CAPSTONE still 6/6; `./arroyo kernel8-test` 0 FAIL; `./arroyo test`
MISSION SUCCESS (x86 unaffected — `vnet` is aarch64-virt-only). Default OFF ⇒ the module + call site vanish
and the smoltcp dep is not pulled ⇒ byte-identical to baseline, and the QEMU invocation is byte-identical
(empty `VNET_ARG`).

### NET-PHY — the shared, arch-neutral smoltcp `phy::Device` adapter (`crate::net_phy`, `crates/kernel/src/net_phy.rs`)

Every NIC seam binds smoltcp the same way — a `phy::Device` whose `receive`/`transmit` shuttle raw L2
frames to/from the driver's rings, with a `RxToken` that hands smoltcp the received buffer and a `TxToken`
that copies the built reply back out. The two aarch64 net drivers (NET-4, VNET) **and** the x86 default net
stack (`smolnet.rs`, the e1000e — SOCK-1..7) each carried a near-identical copy of that boilerplate.
**NET-PHY** hosts it **once**: `SmoltcpPhy<N, O>` — owning the struct-local RX/TX scratch (`FRAME_CAP =
1536`, no heap) — is generic over a small trait

```rust
pub trait RawNic {
    fn rx_frame_raw(out: &mut [u8]) -> Option<usize>; // pop one raw RX frame (recycle the descriptor)
    fn transmit(frame: &[u8]);                          // send one raw L2 frame
    fn mac() -> Option<[u8; 6]>;                         // station MAC, or None if unregistered
}
```

The three methods are **associated functions** (no `self`): each driver reaches its one registered NIC
through a module-static registry (`NET_DEVICE` / `NET4_DEVICE` / `VNET_DEVICE`) behind a short-held lock —
the e1000 `raw_rx`/`raw_tx` discipline (never hold the registry lock across a smoltcp poll).
`rtl8168_tegra.rs` implements `RawNic` for `Rtl8168Nic`, `virtio_net.rs` for `VnetNic`, and `smolnet.rs`
for `E1000Nic`; each bind constructs its phy and drives its own `Interface`/socket loop (NET-4 a bounded
bind-witness poll, VNET a live ICMP echo, x86 the full SOCK-1..7 stack — those stay per-driver). `fmt_mac`
(the boot-log MAC formatter) is shared here too.

**The RX observer seam (`O`).** x86 `smolnet` additionally snoops inbound ARP replies as they cross
`receive()` (smoltcp hides the resolved neighbor MAC, which the `arp`/`ping` shell commands recover by
watching the wire); the aarch64 drivers do not. `SmoltcpPhy<N, O: RxObserver = ()>` is therefore generic
over an RX observer whose `observe` runs on every received frame before the tokens are minted. aarch64 uses
`O = ()` (a zero-cost no-op via `SmoltcpPhy::<_>::new()`, compiling to the exact pre-share datapath); x86
supplies an ARP-snooping observer via `SmoltcpPhy::with_observer(..)`, reproducing its old `receive()`
byte-for-byte.

**Home.** The module lives at the **crate root** (`crates/kernel/src/net_phy.rs`), not under `arch/`,
because it is shared across arches. It cannot live in a module named `net`: the kernel depends on an
**extern crate** `net` (`net::ethernet` / `net::arp`), which a `crate::net` module would shadow inside this
crate. It is gated `#[cfg(any(feature = "net4", feature = "vnet", feature = "smolnet"))]` — each pulls the
optional `smoltcp` dep — so it compiles under any combination and vanishes (with `smoltcp`) when all three
are off. **Zero behavior change**: the factoring is a pure code move — witness lines, feature gates, lock
discipline, and the no-alloc poll paths are the exact code the drivers carried. Gate-confirmed:
`UNAOS_VNET=1 UNAOS_GICV3=1 ./arroyo test-arm` still fires `AARCH64 VNET … => PASS` (4/4 slirp replies) +
CAPSTONE 6/6; `./arroyo test 22` still fires all x86 `SOCK-1..7`/`smolnet` witnesses (SOCK-1 ICMP 4/4 —
the ARP-snoop path); `check` green across the full net4/tegra/vnet/smolnet feature matrix on both arches.

### NET-DHCP — a shared DHCPv4 bring-up helper on the smoltcp seam (`crate::net_phy::dhcp_or_static`)

Both aarch64 NIC seams originally bound their `Interface` to a **hard-coded static address** (VNET the
slirp `10.0.2.15/24`; NET-4 the `192.168.1.2/24` placeholder flagged at the NET-4 landing as wrong,
because "the link's real subnet is a metal input"). **NET-DHCP** is the do-it-right fix: a shared,
arch-neutral helper — `net_phy::dhcp_or_static(prefix, iface, dev, now_ms, timeout_ms, static_ip,
static_prefix, static_gw) -> NetConfig` — that runs smoltcp's `dhcpv4::Socket` over an already-built
`Interface` until a lease is acquired or a bounded timeout elapses, then configures the interface **in
place** and returns the settled `NetConfig { leased, ip, prefix_len, gw }` for the caller's witness.

* **On lease** it applies the leased address + default route and emits
  `NET: DHCP lease ip=<ip>/<prefix> gw=<gw> (server <srv>) => PASS`.
* **On timeout** it emits an honest `NET: no lease within <n> ms — falling back to static <ip>/…` line
  and applies the caller's static values — **the fallback is preserved**, so a link with no DHCP server
  still comes up (the pre-DHCP behaviour is the honest last resort, not deleted).

**Arch-neutral by construction.** The caller supplies a monotonic **millisecond clock** (`now_ms`) that
drives *both* the smoltcp `Instant` fed to `poll` *and* the wall-clock timeout — so the bound is real
time, not iteration count (VNET reads `CNTPCT` via its `now_us()/1000`; NET-4 metal reads `CNTPCT`
directly in a module-local `now_ms()`, both at EL2 before the JC3 drop). The DHCP socket's storage is a
single-slot `SocketSet` scoped to the call — entirely stack-local (no heap growth), dropped on return
before the caller builds its own ICMP socket set. The socket-buffer-less `dhcpv4::Socket::new()` needs
`socket-dhcpv4`, already in every smoltcp feature set the kernel declares. **x86 `smolnet` is untouched
this arc** — the helper is trivially reusable there (a future fold: `smolnet` would call the same
`dhcp_or_static` in place of its static bind).

**VNET (M2, QEMU-proven).** `bind_and_ping` now calls `dhcp_or_static` first (3 s bound), then pings the
gateway of whichever config it settled on. slirp's built-in DHCP server hands out the exact static
values, so a healthy run **leases** them rather than falling back:

```text
:: AARCH64 VNET: NET: DHCP discover (timeout 3000 ms) ::
:: AARCH64 VNET: NET: DHCP lease ip=10.0.2.15/24 gw=10.0.2.2 (server 10.0.2.2) => PASS ::
:: AARCH64 VNET: ping 10.0.2.2 RTT 4248 us (4/4 sent, 4/4 replies) [dhcp] => PASS ::
```

Gate of record: `UNAOS_VNET=1 UNAOS_GICV3=1 ./arroyo test-arm 40` — DHCP lease PASS + ping 4/4 `[dhcp]`
PASS + CAPSTONE 6/6, no `FAIL`.

**NET-4 metal (M3, compile-tested off metal).** `bind_smoltcp` runs `dhcp_or_static` first (5 s bound)
before the bounded bind-witness poll; the static `192.168.1.2/24` is now the fallback, not the primary.
QEMU models no Tegra234 RC so this metal path never runs on virt — correctness is `check` across the
net4/tegra matrix + the RTL8168/slirp seam equivalence VNET proves. The bench runbook's expected serial
chain (`scripts/orin-net4-bench.md`) now carries the DHCP lines before the ring/ping expectations. On a
devkit link with a DHCP server the witness line reports `[dhcp]`; on a DHCP-less link it reports
`[static]` after the bounded fallback.

## PI-V3D — VideoCore VI (V3D 4.2) GPU foundation on the Pi 4 (Arc PI-V3D-1)

The first GPU silicon UnaOS touches. The target is **not** a triangle: it proves the full
non-graphics chain — firmware power domain, clock, MMIO register access, the V3D-private MMU, a
control-list fetch, and a tile store — with the smallest job that exercises all of it: **the GPU
clears a buffer to a known colour and the CPU verifies the bytes**. A triangle (binner control list
+ shader record) is the explicit *next* arc; nothing here starts it. All code lives in
`arch/aarch64/v3d.rs` behind the `v3d` cargo feature (`UNAOS_V3D=1`, implies `baremetal` ⇒ `pi`),
plus two `v3d`-gated firmware helpers in `arch/aarch64/mailbox.rs`. Knob-off, the module and its call
site vanish and the `kernel8` image is **byte-identical to baseline** (verified: `4337453747e7…`).

**Call site (a byte-identity note).** The bring-up is triggered from the tail of
`mailbox::init_framebuffer` (the VideoCore framebuffer path — exactly the surface M3 blits into),
*not* from the middle of `kernel_main`. Inserting a gated block into `kernel_main` shifts the embedded
panic-location line numbers of every aarch64 statement below it (a positional artifact — a single
blank line at that point changes the image hash), which would break the knob-off byte-identity gate.
A gated call at the end of the last function in `mailbox.rs` shifts nothing, so knob-off is bit-exact
to baseline while knob-on runs the full chain. The site is single-threaded (boot, pre-SMP, mailbox
idle) and has the framebuffer in hand — the same preconditions the BSP-post-`emmc2` spot would give,
minus the line-shift.

### QEMU vs metal — the honesty boundary

**QEMU `raspi4b` does not model V3D.** The V3D hub base `0xFEC00000` happens to be backed (reads
return 0), but the V3D **core** block at `+0x4000` is unmapped — a read there raises a *synchronous
external abort* (`ESR=0x96000010`, EC=0x25, IFSC=0x10 "external abort, not on a translation walk";
the Device window itself is MMU-mapped by `boot.rs` L1[3], so this is a bus abort from an unbacked
address, not a translation fault). Because `AARCH64 EXCEPTION` is a forbidden regression pattern, the
probe reads **hub `IDENT0` first and decides on it alone**: live (non-zero, non-all-ones) ⇒ real
silicon, proceed to the core registers; not-live (QEMU's 0) ⇒ print the graceful-degradation line and
return *before touching any core register*. So in QEMU the arc's only observable effect is:

```
:: V3D: PI-V3D-1 bring-up starting (VideoCore VI / V3D 4.2) ::
:: V3D: power domain 10 ON ::                 (QEMU models the firmware power/clock/clock-state tags)
:: V3D: clock id 5 rate set to 500000000 Hz ::
:: V3D: clock id 5 gate ENABLED (active) ::   (PI-V3D-2: SET_CLOCK_STATE opens the gate)
:: V3D: probe verdict BLOCK-DOWN — hub IDENT0 = 0x00000000 (block absent/unpowered; expected in QEMU raspi4b) — GPU bring-up skipped, graceful degradation ::
```

On metal, the corrected enable sequence is expected to yield `BLOCK-UP` with a live identity word; the
PI-V3D-1 false-pass value (`0xdeadbeef`) now yields the distinct `BUS-POISON` verdict, fail-closed.

Everything past the presence gate (MMU program, clear job) is **ATTENDED-METAL-UNVERIFIED**: written
correct-by-construction against the references below, exercised only at an attended Pi sitting. Do
**not** treat "no V3D in QEMU" as a divergence.

### The chain (M1–M4)

- **M1 — power, clock, probe.** Firmware mailbox `SET_DOMAIN_STATE` (tag `0x00038030`, domain 10 =
  V3D, state 1) **then** `SET_CLOCK_RATE` (tag `0x00038002`, clock id 5 = V3D, 500 MHz) **then**
  `SET_CLOCK_STATE` (tag `0x00038001`, clock id 5, on) — in that order (a powered-but-unclocked block
  reads garbage registers). The `SET_CLOCK_STATE` gate-enable is the **PI-V3D-2** addition: the RPi
  firmware treats a clock's rate and its enable gate *independently*, so `SET_CLOCK_RATE` alone
  programs the frequency but leaves the gate closed — the block stays powered-but-unclocked and its
  registers read open-bus poison. After a bounded settle, map the hub (`0xFEC00000`) + core 0
  (`+0x4000`), read `HUB_IDENT0..3` / `CTL_IDENT0..2`, decode the tech version (expect V3D 4.2 on the
  Pi 4). The legacy VC4 `Enable_QPU`/set-power tags are **not** the Pi-4 path.
- **M2 — the V3D MMU.** The big VC4→VC6 structural change: CLE fetches and tile stores go through a
  V3D-private page table. We build a **flat, confined identity** table — one `u32` PTE per 4 KiB of
  iova, `pte = VALID | WRITEABLE | (phys>>12)`, mapping **only** the buffer arena's own pages
  (`iova == phys`) and leaving every other PTE invalid. Programmed via hub `V3D_MMU_PT_PA_BASE` (base
  in pages), `V3D_MMU_CTL` (enable + PT-invalid/write-violation **abort** policy), the illegal-address
  catcher, then an MMUC flush + a TLB clear polled to completion with a finite backstop. *Confinement
  is the review-lens property:* the GPU can reach the arena and nothing else — a stray address faults
  in the V3D MMU rather than scribbling kernel RAM.
- **M3 — the clear job.** Build a render-only control list (no binner, no shaders) in the arena
  (`TILE_RENDERING_MODE_CFG` + `CLEAR_COLORS` + per-tile `TILE_COORDINATES` +
  `STORE_TILE_BUFFER_GENERAL` + `END_OF_TILE_MARKER` + `END_OF_RENDERING`), pre-seed the target with a
  sentinel, `clean_range` the CL + target to RAM, kick **CT1** (the render queue) via `CT1QBA`/`CT1QEA`,
  poll `CT1CS.CTRUN` to idle with a **finite ~500 ms backstop** (never an unbounded spin — the
  ORIN-SMP anti-hang discipline), `clean_invalidate_range` the target, and have the CPU byte-verify it
  equals the clear colour. On success the 64×64 result is blitted into the panel framebuffer (a
  metal visible witness). The RCL packet framing, target pointer, clear value, and tile loop are all
  present and arena-bounds-checked; the exact 4.2 per-packet field packing is the attended-metal
  refinement.
- **M4 — cache-maintenance audit.** V3D is **not** coherent with the A72 data cache. Every buffer the
  CPU writes for the GPU (page table, control list, target sentinel) is `cache::clean_range`d before
  the kick; every buffer the GPU writes for the CPU (the target) is `cache::clean_invalidate_range`d
  before the readback. No-ops in QEMU, load-bearing on metal — exactly the "works in QEMU, black
  screen on metal" class this kernel has been bitten by. The MMIO window needs no new mapping: the V3D
  hub/core sit in the `0xC0000000–0xFFFFFFFF` Device-nGnRnE GiB already mapped by `boot.rs` L1[3].

### Memory-safety invariant (the arc's review lens)

The GPU reaches RAM only through PTEs we mark VALID, and we mark valid **only** the arena's own
pages. Every V3D-visible address written into a control list (the store target, the CL begin/end
addresses handed to CT1) is bounds-checked to lie inside the arena before the kick (`arena_contains`);
the CL writer (`RclWriter`) saturates at the arena end and can never append past it; the page-table
fill is bounded by `PT_CAP` and refuses (fail-closed) if the arena would not fit. A control list that
referenced any address outside the arena would fault in the V3D MMU, not corrupt kernel memory.

### PI-V3D-2 — the poison-honest probe + the enable-sequence fix (fix-forward)

PI-V3D-1's probe **false-PASSED on metal.** The attended Pi sitting (2026-07-17) found every V3D
IDENT register reading `0xdeadbeef` — open-bus firmware fill, the block never decoded — yet the
liveness gate (`ident_looks_live`: reject only `0` and `0xffffffff`) treated the non-zero word as
"present" and proceeded, until the V3D MMU backstop caught reality and fail-closed cleanly. QEMU's
`raspi4b` does not model V3D, so nothing past the probe had ever run anywhere; the gate's blind spot
was invisible until silicon. Peter's ruling: **leave PI-V3D-1 merged, fix-forward as V3D-2.** Two
legs, both landed here:

**Leg 1 — poison-honest probe (`v3d.rs`).** The gate now discriminates **three** verdicts, each with
a distinct serial line, and only one proceeds:
  * **BLOCK-UP** — a live, non-zero, non-poison identity word → proceed to the core registers.
  * **BLOCK-DOWN** — `HUB_IDENT0 == 0x00000000` (absent / unpowered; QEMU raspi4b's hub-base read) →
    skip cleanly, graceful degradation.
  * **BUS-POISON** — `HUB_IDENT0` matches an open-bus / firmware-fill signature (`0xffffffff` or
    `0xdeadbeef`) → skip, **fail-closed**. This is the exact PI-V3D-1 metal value; it is now an
    ABSENT-DECODE verdict, never "present."
`is_poison()` mirrors `pcie_probe::is_poison` (the poison-rejection rule, cited above). Both BLOCK-DOWN
and BUS-POISON return **before any core-register access**, so neither can raise the forbidden
`AARCH64 EXCEPTION`. The probe retries a poison read within a short bounded settle window (finite off
CNTPCT) before declaring BUS-POISON, to allow a freshly powered block a moment to answer.

**Leg 2 — the enable-sequence gap (`mailbox.rs` + `v3d.rs`).** Root cause of the metal false-pass:
power (`SET_DOMAIN_STATE`) and rate (`SET_CLOCK_RATE`) both ACKed, but the V3D clock **gate was never
opened** — the RPi firmware treats rate and enable-state as independent, and `SET_CLOCK_RATE` does not
enable a gated clock. A new `mailbox::set_clock_state` (tag `SET_CLOCK_STATE`, `0x00038001`) opens the
gate explicitly and requires the firmware to confirm the clock **present AND active** before the probe
runs; a bounded settle then precedes the first register read. On metal the corrected sequence is
expected to read a real V3D identity (BLOCK-UP) instead of poison — **metal verification is deferred to
the next attended Pi sitting** (this is a QEMU/metal divergence class by construction; QEMU models the
tags and reports BLOCK-DOWN). Knob-off byte-identity to baseline is preserved: every change is inside
`#[cfg(feature = "v3d")]`-gated code.

### PI-V3D-3 — the PM / ASB enable step (the enable-sequence refinement after V3D-2's metal refutation)

**The V3D-2 metal verdict (2026-07-18, LC-metal R22, non-relitigable ground truth).** One boot,
`~/unaos-bench/pi-serial-2026-07-18-r22-v3d2.log`:
```
:: V3D: power domain 10 ON ::
:: V3D: clock id 5 rate set to 500000000 Hz ::
:: V3D: clock id 5 gate ENABLED (active) ::
:: V3D: probe verdict BUS-POISON — hub IDENT0 = 0xdeadbeef (open-bus/firmware fill, NOT a live
   register — the powered+clocked path did not bring the block up) — GPU bring-up skipped, fail-closed ::
```
Leg 1 (the poison-honest probe) **CONFIRMED** — `0xdeadbeef` is now correctly named open-bus and
fail-closes cleanly (no MMU-backstop halt, no exception, boot continues). Leg 2 (the clock-gate as the
enable fix) **REFUTED**: `set_clock_state` demonstrably worked (gate ENABLED/active) and the block still
did not decode. **Conclusion of record: the RPi firmware property-channel power+clock path is NOT
sufficient to decode the V3D block on BCM2711.**

**The ASB adjudication (Linux `drivers/soc/bcm/bcm2835-power.c` + `bcm2711.dtsi`, rpi-6.1.y).** On
BCM2711 the V3D power domain (`BCM2835_POWER_DOMAIN_GRAFX_V3D`) is brought up by
`bcm2835_asb_power_on(PM_GRAFX, ASB_V3D_M_CTRL, ASB_V3D_S_CTRL, PM_V3DRSTN)`. The PM_POWUP / inrush /
memory-repair core sequence (`bcm2835_power_power_on`) is **skipped on BCM2711** (`if (power->rpivid_asb)
return 0`) — the firmware already does it, which is why our mailbox `SET_DOMAIN_STATE` domain 10 ACKs.
What the firmware property path does **not** do, and what `bcm2835_asb_power_on` still runs on BCM2711,
is the missing piece:
  1. **Deassert the V3D reset** — set `PM_V3DRSTN` (bit 6) in `PM_GRAFX` (offset `0x10c` in the PM block
     at ARM PA `0xFE10_0000`), written with the **PM password** `0x5A000000` in the top byte.
  2. **Release the two async AXI bridges** — clear `ASB_REQ_STOP` (bit 0) in `ASB_V3D_M_CTRL` (offset
     `0x0c`) then `ASB_V3D_S_CTRL` (offset `0x08`), each written with the PM password, and wait for
     `ASB_ACK` (bit 1) to clear. **The V3D ASB registers live in the `rpivid_asb` block, not the legacy
     `asb` block** — in the DT the `pm` node's third reg range is `<0x7ec11000 0x20>` "rpivid_asb", and
     `bcm2835_asb_control` routes `ASB_V3D_{S,M}_CTRL` to `power->rpivid_asb` on BCM2711 (ARM PA
     `0xFEC1_1000`).

Both bases are inside the `boot.rs` L1[3] Device-nGnRnE window (`0xC000_0000–0xFFFF_FFFF`) — no new MMU
mapping. **The firmware power/rate/gate steps are KEPT** (ACKed-working, still necessary — they stand in
for the skipped PM_POWUP sequence); the PM/ASB step is **added after them**, before the probe.

**Implementation (`v3d.rs::enable_pm_asb`).** Announced-before-issue writes, PM-password discipline,
poison-honest readbacks at each stage, a finite CNTPCT backstop on each ASB `ACK`-clear wait. Best-effort
by design: a bridge that never ACKs (or reads poison) is logged and bring-up proceeds — the `IDENT0`
probe that follows is the real verdict gate (it BUS-POISONs honestly if the block still did not decode).
Nothing here can fault or hang, so QEMU (which models neither `rpivid_asb` nor V3D) stays on the honest
**BLOCK-DOWN**: the ASB reads return 0, `ACK` is already clear, no wait fires. **On metal the
discriminating expectation becomes BLOCK-UP** (a live V3D identity); if it still reads poison the probe
fail-closes with `BUS-POISON` and the raw IDENT word feeds the next refinement — that is honest data, not
a STOP.

The new QEMU chain (verbatim), between the gate-enable and the probe:
```
:: V3D: PM/ASB deassert V3D reset — PM_GRAFX 0x00000000 -> set PM_V3DRSTN (pw) ::
:: V3D: PM_GRAFX readback 0x00000000 ::
:: V3D: PM/ASB release V3D master (ASB_V3D_M_CTRL) — cur 0x00000000 -> clear ASB_REQ_STOP (pw) ::
:: V3D: PM/ASB V3D master (ASB_V3D_M_CTRL) readback 0x00000000 — ACK clear (bridge released) ::
:: V3D: PM/ASB release V3D slave  (ASB_V3D_S_CTRL) — cur 0x00000000 -> clear ASB_REQ_STOP (pw) ::
:: V3D: PM/ASB V3D slave  (ASB_V3D_S_CTRL) readback 0x00000000 — ACK clear (bridge released) ::
:: V3D: probe verdict BLOCK-DOWN — hub IDENT0 = 0x00000000 (block absent/unpowered; expected in QEMU raspi4b) ...
```

### PI-V3D-4 — the M2 MMU program that read back zero (fabricated register constants)

**The V3D-3 metal verdict (2026-07-18, LC-metal R22 sitting-2, non-relitigable ground truth).** The
PM/ASB step landed: the probe now reaches **BLOCK-UP** on silicon with a live V3D identity, and the
hub + core IDENT windows all read real values:
```
:: V3D: probe verdict BLOCK-UP — hub IDENT0 = 0x42554856 (live V3D identity) ::
:: V3D: HUB_IDENT1..3 = 0x000e1124 0x00000100 0x00000e00 ::
:: V3D: CTL_IDENT0..2 = 0x04443356 0x81001422 0x40078121 ::
:: V3D: MMU CTL=0x00000000 VIO_ADDR=0x00000000 DEBUG=0x00000000 (mapped 64 arena pages @ 0x154000) ::
:: V3D: M2 MMU program FAILED — halting bring-up (fail-closed) ::
```
So the block is powered, clocked, out of reset, bridged, and decoding — every IDENT is live — yet the
MMU register window at hub `+0x1200` reads all-zero after programming, and the enable-verify fails
closed.

**Root cause: the `V3D_MMU_CTL_*` bit constants and two MMU offsets in `v3d.rs` were fabricated, not
transcribed from `v3d_regs.h`.** The old constants placed the control bits at the *top* of the word
(`ENABLE=1<<31`, `PT_INVALID_ENABLE=1<<30`, `PT_INVALID_ABORT=1<<29`, `WRITE_VIOLATION_ABORT=1<<21`,
`TLB_CLEAR=1<<3`, `TLB_CLEARING=1<<2`). The real hardware layout is at the *bottom*:
`ENABLE=BIT(0)`, `PT_INVALID_ENABLE=BIT(16)`, `PT_INVALID_ABORT=BIT(19)`,
`WRITE_VIOLATION_ABORT=BIT(11)`, `TLB_CLEAR=BIT(2)`, `TLB_CLEARING=BIT(7)`. Consequences, exactly
matching the capture:
  1. The "enable" write (`0xE0200000`) set only **reserved** bits — real `ENABLE` (bit 0) stayed
     clear, so the MMU was **never enabled**.
  2. Reserved/undefined bits do not latch, so the `V3D_MMU_CTL` readback returns `0x00000000`.
  3. The verify `ctl & ENABLE(=1<<31)` reads zero → `program_mmu` fail-closes and halts M2. This is the
     verbatim `MMU CTL=0x00000000 … M2 MMU program FAILED` line — a pure software constants bug, not a
     silicon or bring-up defect.

Two register **offsets** were also off by a slot: `VIO_ADDR` pointed at `V3D_MMU_HIT` (`0x1208`) and
`DEBUG_INFO` at `V3D_MMU_VIO_ADDR` (`0x1234`). Corrected to the `v3d_regs.h` map
(`0x1230 ILLEGAL_ADDR · 0x1234 VIO_ADDR · 0x1238 DEBUG_INFO`). (The PTE bits `VALID=BIT(28)` /
`WRITEABLE=BIT(29)`, the `MMUC_CONTROL` bits, and `ILLEGAL_ADDR_ENABLE=BIT(31)` were already correct
and are unchanged.)

**Fix (`v3d.rs`).** The constants are now transcribed verbatim from `torvalds/linux`
`drivers/gpu/drm/v3d/v3d_regs.h` (with a comment recording the corrected slot map). `program_mmu` now
(a) prints the values it is about to program (`PT_PA_BASE`, `CTL`, `ILLEGAL_ADDR`), (b) issues a
`dsb sy` between the programming writes and the readback so the program→verify handoff across the async
AXI bridge is explicit, and (c) prints a single richer readback line — `CTL`, decoded `ENABLE=`,
`PT_PA_BASE`, `VIO_ADDR`, `DEBUG` — so the next metal verdict is one line. Fail-closed posture is
unchanged: if `CTL.ENABLE` still does not latch, M2 halts exactly as before and the SError-drain runs.

New witness lines (metal — QEMU stays BLOCK-DOWN and never reaches M2):
```
:: V3D: MMU program — PT_PA_BASE<=0x000000NN (pt@0xNNNNN) CTL<=0x00090801 ILLEGAL_ADDR<=0x800000NN ::
:: V3D: MMU readback CTL=0x000NNNNN (ENABLE=1) PT_PA_BASE=0x000000NN VIO_ADDR=0x00000000 DEBUG=0x00NNNNNN (mapped 64 arena pages @ 0x154000) ::
```
The programmed `CTL` value is now `0x00090801` = `ENABLE(0) | WRITE_VIOLATION_ABORT(11) |
PT_INVALID_ENABLE(16) | PT_INVALID_ABORT(19)`. **Metal-owed:** confirm `ENABLE=1` on the readback and
that `DEBUG_INFO` decodes a plausible VA/PA width + MMU version (M2 PASS), then M3.

### PI-V3D-5 — the M3 clear-job wrote nothing (two-class instrumentation)

**The V3D-4 metal verdict (boot-P1, 2026-07-20, LC-metal R23s1).** With PI-V3D-4's corrected MMU
constants the block now programs its MMU and M2 passes; M3 then fails:
```
:: V3D: verify mismatch at word 0 — got 0xdeadbeef expect 0x00a68cff ::
:: V3D: M3 clear-job did not verify ::
```
`0xdeadbeef` is the CPU-side sentinel `fill_target` pre-seeds before the kick, so the verify proves
the **GPU wrote nothing to the target** (or wrote elsewhere and DRAM at the target still holds the
sentinel). Two failure classes fit that single symptom and cannot be told apart off-metal:
  - **Class A — job never ran.** The CLE never accepted/executed the render list (a `CT1QBA/QEA`
    kick that the engine ignored, or `CTRUN` that never latched). The store never issued.
  - **Class B — job ran but the store landed off-target.** Either the store address faulted in the
    V3D MMU (wrote nowhere), or the placeholder RCL packet encoding stored to the wrong address (the
    packet field layout in `build_rcl` is an admitted attended-metal refinement, the *next* arc), or
    a stale CPU cache line masked a real GPU write on the verify read.

**Off-metal audit of the PI-V3D-4 MMU constants (no provable defect found).** Against BCM2711 V3D 4.2
(`v3d_regs.h` / `v3d_mmu.c`): the `PT_PA_BASE` load is `pt_paddr >> V3D_MMU_PAGE_SHIFT(12)` ✓; the
PTE encoding is `VALID(28) | WRITEABLE(29) | (phys>>12)` with an identity map (iova==phys) ✓; the
programmed `CTL` (`ENABLE(0) | PT_INVALID_ENABLE(16) | PT_INVALID_ABORT(19) | WRITE_VIOLATION_ABORT(11)`)
matches the register's bottom-of-word layout ✓; the CL/job addresses are V3D **IOVAs** that, under the
identity map, equal the ARM PA the arena lives at, and the arena's PTEs are the ones marked valid ✓;
the verify's `clean_invalidate_range` is safe because the target line was published *clean* by the
pre-kick `clean_range` (the clean half writes nothing back, the invalidate forces a DRAM re-load) ✓.
**No load-bearing MMU constant is provably wrong** — so this arc adds the discriminating
instrumentation rather than a speculative constant change. (The witness-only offsets `VIO_ADDR`/
`VIO_ID`/`DEBUG_INFO` are as PI-V3D-4 transcribed; they gate nothing.)

**Instrumentation (`v3d.rs::clear_job`, all reads — programs nothing new).** Around the CT1 kick:
  1. **Class-A discriminator.** Snapshot `CT1CS` immediately *before* the kick (`pre`), *after*
     writing `CT1QBA/QEA` with a `dsb` (`kicked`), and after the poll (`done`); read `CT1CA` (the
     CLE's current execution address). `CTRUN` latched-then-cleared **or** `CT1CA != BA` ⇒ the CLE
     executed; `CTRUN` never latched **and** `CT1CA == BA` ⇒ **CLASS-A JOB-NEVER-RAN**.
  2. **Class-B discriminator.** Read `V3D_MMU_CTL` and decode its hardware-set fault bits
     `PT_INVALID(20)`, `WRITE_VIOLATION(12)`, `CAP_EXCEEDED(27)`, plus `VIO_ADDR`/`VIO_ID`. Any fault
     bit ⇒ **CLASS-B MMU-FAULT** (the store faulted, wrote nowhere) and `VIO_ADDR` names where. No
     fault but the CLE ran and the target is still the sentinel ⇒ **CLASS-B RAN-NO-FAULT** (store
     landed off-target — the RCL-encoding case, the next arc). The cache sub-case is already defeated
     by the invalidated verify read.
  3. **SError-drain correlation.** A faulting V3D store can leave a latent async external abort that
     the global SError-drain would otherwise consume unlabelled at bring-up exit (or fire at the
     first timer tick). A `serror_drain_request("v3d: M3 clear-job kick window")` is issued right
     after the poll, so a `consumed N latent async abort(s) … [v3d: M3 clear-job kick window]` line —
     if any — is unambiguously correlated with the M3 store, not with M1/M2. Zero drained ⇒ the store
     raised no bus fault.

QEMU `raspi4b` models no V3D, so it stays on **BLOCK-DOWN** and never reaches M3 — the new lines are
metal-only by construction (the module is entirely `v3d`-feature-gated, so knob-off images are
byte-identical to baseline).

**Expected boot-P2 witness lines (metal).** Between the `M2 MMU PASS` line and the verify result:
```
:: V3D: M3 clue — CT1CS pre=0x……… kicked=0x……… done=0x……… CT0CS=0x……… CT1CA=0x……… (BA=0x……… EA=0x………) — <CLASS-A JOB-NEVER-RAN | CLASS-B MMU-FAULT | CLASS-B RAN-NO-FAULT | INDETERMINATE> ::
:: V3D: M3 clue — MMU_CTL=0x……… (PT_INVALID=n WRITE_VIOLATION=n CAP_EXCEEDED=n) VIO_ADDR=0x……… VIO_ID=0x……… ::
```
plus, iff the store faulted, one `:: SERROR-DRAIN: consumed N latent async abort(s) … [v3d: M3 clear-job kick window] … ::`. The class label + `VIO_ADDR`/drain trio route the next arc: Class A → CLE kick/ring shape; Class-B MMU-FAULT → the store address vs the arena map; Class-B RAN-NO-FAULT → the `build_rcl` packet encoding.

### PI-V3D-6 — the real render control list (the placeholder `build_rcl` convicted at boot-P2)

**The boot-P2 verdict (2026-07-20, LC-metal R23s1).** PI-V3D-5's discriminator returned **CLASS-B
RAN-NO-FAULT**: `CT1CS pre=0 kicked=0 done=0 CT0CS=0 CT1CA=0 (BA=…, EA=BA+0x1a)`, `MMU_CTL=0x00090801`
with every fault bit `0`. The CLE consumed the `0x1a`-byte list to completion with no MMU fault, but
the store never targeted the buffer. PI-V3D-4's MMU constants are exonerated (audited + metal-clean);
the admitted-placeholder `build_rcl` was the convicted culprit.

**What the placeholder got wrong, at the packet level.** It wrote a stream of bare opcode *bytes* with
**no field bit-packing at all**, plus several wrong opcodes and a structurally impossible render:
- **No field packing.** Each packet was `w.u8(opcode)` followed by a couple of raw `u16`/`u32`s. V3D
  packets pack named fields at specific bit offsets after the opcode byte; a bare stream sets none of
  them (sub-ids, BPP, format, stride, buffer-select all read as 0/garbage).
- **Wrong opcodes.** `114` was used for "clear colors" — `114` is *Blend Enables*; the clear color is
  sub-id 3 of `TILE_RENDERING_MODE_CFG` (`121`). `125` was used for "end-of-tile marker" — `125` is
  *Tile Coordinates Implicit*; the real End-of-Tile Marker is `27`.
- **Malformed STORE.** `STORE_TILE_BUFFER_GENERAL` (`29`, correct opcode) had the target address at
  the wrong byte offset (the address field is a full 32-bit slot at packet byte 9, XML `start=64`) and
  none of the Output-Image-Format / Memory-Format / stride / Buffer-to-Store fields — so even had a
  tile been rendered, the store had no valid destination format.
- **No supertile execution.** There was no `MULTICORE_RENDERING_SUPERTILE_CFG` and, fatally, no
  `SUPERTILE_COORDINATES` — nothing ever triggered a tile to render/store. The `0x1a` bytes ran to
  the `Halt` and wrote nowhere: exactly CLASS-B RAN-NO-FAULT.

**The fix — a correct V3D 4.2 two-level render list.** `build_rcl` now emits the real render-only
clear+store as Mesa builds it (`v3dX(emit_rcl)` + `emit_render_layer` +
`v3d_rcl_emit_generic_per_tile_list`), for a single 64×64 tile = single supertile, no binned geometry:
- **Main list** (`OFF_RCL`, what CT1 executes): `TILE_RENDERING_MODE_CFG` **Common** (64×64, 1 RT,
  32-bit BPP) → **Clear Colors Part1** (RT0 low-32 = `0x00A68CFF`) → **Color** (RT0 32-bit BPP,
  internal type `8` = rgba8 unorm, clamp none) → **ZS Clear Values** (ends config) →
  `TILE_LIST_INITIAL_BLOCK_SIZE` → `MULTICORE_RENDERING_TILE_LIST_SET_BASE` →
  `MULTICORE_RENDERING_SUPERTILE_CFG` (1×1) → the initial tile-buffer clear (the GFXH-1742 double
  dummy-store + `CLEAR_TILE_BUFFERS`) → `FLUSH_VCD_CACHE` → `START_ADDRESS_OF_GENERIC_TILE_LIST`
  (pointing at the sub-list) → `SUPERTILE_COORDINATES(0,0)` → `END_OF_RENDERING` (Halt).
- **Generic per-tile sub-list** (`OFF_SUBLIST`, branched to per supertile): `TILE_COORDINATES_IMPLICIT`
  → `END_OF_LOADS` → `PRIM_LIST_FORMAT` (triangles) → `SET_INSTANCEID(0)` → **`STORE_TILE_BUFFER_GENERAL`
  (RT0 → target, raster, rgba8, 256-byte stride, address at byte 9)** → `CLEAR_TILE_BUFFERS` →
  `END_OF_TILE_MARKER` → `RETURN_FROM_SUB_LIST`. `BRANCH_TO_IMPLICIT_TILE_LIST` is deliberately omitted
  (no binned geometry, so the tile-alloc base is never dereferenced).

Every opcode, field bit-offset, size, enum value and packet length is transcribed verbatim from Mesa
`src/broadcom/cle/v3d_packet_v33.xml` (`gen="3.3" max_ver="42"`); the packing convention (opcode byte
0, XML `start` bits relative to the bit after the opcode, length = `max(field_end)/8 + 1`) is from
Mesa `gen_pack_header.py`; the packet ordering is from `src/gallium/drivers/v3d/v3dx_rcl.c`. **Mesa is
MIT-licensed — verbatim-liftable with attribution** (contrast the Linux-kernel `v3d` GPL-2.0-only
sources, which remain facts-only; none are used here). The sub-list is `cache::clean_range`d for the
non-coherent GPU alongside the main list + target.

**CT1CA-reads-0 nuance (carried forward).** boot-P2 showed `CT1CA=0` *after* the malformed run. The
PI-V3D-5 clue decode treats `CT1CA != BA` as one "ran" witness; if `CT1CA` still latches `0` after this
*correct* list executes on metal, extend the clue-line decode (CT1CA may latch differently than
assumed) rather than reading it as job-never-ran — the CLASS label and `SUPERTILE`/store evidence lead.

**Expected boot-P3 lines (metal).** With the block **BLOCK-UP** on silicon: the M3 clue line should now
report **CLASS-B RAN-NO-FAULT retired** — `CTRUN` latched-then-cleared, no MMU fault — and the verify:
```
:: V3D: M3 clear-job PASS (GPU cleared buffer; CPU byte-verified) ::
```
i.e. every 32-bit word of the target reads `0x00A68CFF` (the first correct V3D-rendered pixels on the
Pi), with the panel blit as the visible witness. QEMU `raspi4b` still stops at BLOCK-DOWN (no V3D
modelled), so this list is correct-by-construction against the cited Mesa sources and refined at the
attended sitting.

### PI-V3D-7 — CT1CA never left zero: the kick went to fabricated queue-register offsets

**The boot-P3 verdict (2026-07-20, LC-metal R23s1).** With the correct Mesa-shaped RCL aboard
(`EA=BA+0x16006a`), the M3 clue still read `CT1CS pre=0 kicked=0 done=0 CT0CS=0 CT1CA=0` with
`MMU_CTL=0x00090801` and every fault bit `0`. PI-V3D-6's RCL is exonerated; the clue's **CLASS-B
RAN-NO-FAULT** label was **wrong**. `CT1CA` stuck at `0` (never advanced, never `== BA`) together with
`CTRUN` never observed in any snapshot means the render CLE **never started** — a CLASS-A "job never
ran", not a job that ran and stored off-target.

**Root cause of the kick failure — fabricated CT1 queue-register offsets.** Submitting a V3D render job
is: write the list's begin address to `CT1QBA`, then write its end address to `CT1QEA`; the **`CT1QEA`
write is the CLE's GO trigger** (kernel `v3d_gem`/`v3d_regs.h` submit path). The code had
`CT1QBA = 0x324` and `CT1QEA = 0x334` — **neither is inside the CLE register block** (which runs
`0x100`–`0x178`, ending at `CT1QCFG`). The verbatim `v3d_regs.h` slots are `CT0QBA 0x160` / `CT1QBA
0x164` and `CT0QEA 0x168` / `CT1QEA 0x16c`. The GO write therefore landed on an undefined address; the
real `CT1QEA` (`0x16c`) never fired, so CT1 never fetched — `CT1CA` stayed `0`, `CTRUN` never latched.
Same **fabricated-register-offset** class as the PI-V3D-4 MMU-constant bug; `CT1CS 0x104` and `CT1CA
0x114` were already correct. Fix: correct both queue offsets to the transcribed values (register
offsets are hardware facts — safe to lift from the GPL-2.0-only header).

**The discriminator fix (the mislabel).** The old "ran" test was `(cs_kicked & CTRUN) || CT1CA != BA`.
A never-started CLE **also** satisfies `CT1CA != BA`, because its `CT1CA` reads `0` (≠ the non-zero
`BA`) — a false positive that convicted PI-V3D-6's innocent RCL. Corrected truth table: the CLE ran
**only** if `CTRUN` was ever observed set (in any of pre/kicked/done) **OR** `CT1CA` actually advanced
*into* the list range `(BA, EA]` (not sitting at `0` or `BA`). CLASS-A (job never ran) = `CTRUN` never
observed **AND** `CT1CA` never advanced from `0`/`BA`. CLASS-A is now tested before the `!idled`
backstop (a never-started CLE also hits the backstop, but "never ran" is the more specific verdict).

**Tighter kick witness.** The kick now samples `CT1CA` (not just `CT1CS`) at three points — before the
kick (`ca_pre`), immediately after the GO write (`ca_kicked`), and after the poll (`ct1ca`) — with a
`dsb` between the `QBA` and `QEA` writes so BA is latched before the GO fires. The clue line prints the
full `CT1CS`/`CT1CA` pre/kicked/done triples plus a decoded `ran=` flag, so boot-P4 is decisive either
way.

**Expected boot-P4 lines (metal, BLOCK-UP).** With the GO write now reaching the real `CT1QEA`, the M3
clue should show `CTRUN` latch in `kicked` and `CT1CA` advance off `0` into `(BA, EA]`, then either the
verify passes or a *new* CLASS (MMU-FAULT / RAN-NO-FAULT) is reported against a CLE that actually ran:
```
:: V3D: M3 clue — CT1CS pre=0x… kicked=0x…20 done=0x… CT1CA pre=0x00000000 kicked=0x…(in (BA,EA]) done=0x… CT0CS=0x… (BA=…, EA=…) ran=1 — CLASS-… ::
:: V3D: M3 clear-job PASS (GPU cleared buffer; CPU byte-verified) ::   (on success)
```
A repeat of `CT1CA=0 … ran=0 … CLASS-A` after this fix would mean the block is up but the queue-submit
path itself is refused on this part (the "does V3D 4.2 need a non-CTnQ submit path" hypothesis) — but
the submit path here matches exactly what the kernel v3d driver writes for render, so the corrected
offsets are the expected resolution. QEMU `raspi4b` still stops at BLOCK-DOWN (no V3D modelled).

### PI-V3D-8 — M4: the first triangle (bin on CT0 → render on CT1 → CPU sample-verify)

M1–M3 proved the non-graphics chain and the render side (RCL + tile stores). **M4 adds the binning
side (CT0)** — the coordinate shader + PTB path that turns vertices into per-tile primitive lists —
and a render pass that **consumes** those lists via `BRANCH_TO_IMPLICIT_TILE_LIST`. Shape: a single
64×64 tile / one supertile / one triangle. The M3 clear-job runs first and unchanged as the
**regression witness**; M4 lives in its own arena regions (all `≥ 0xC000`, all inside the identity MMU
map) and never touches M3's buffers.

**The pipeline (two kicks).** (1) A **BIN** job on CT0: `NUMBER_OF_LAYERS` → `TILE_BINNING_MODE_CFG`
(v42) → `FLUSH_VCD_CACHE` → `START_TILE_BINNING` → `VCM_CACHE_SIZE` → `GL_SHADER_STATE` (points at the
shader-state record) → `VERTEX_ARRAY_PRIMS` (3 verts, mode `TRIANGLES`) → `FLUSH`. Submitted by
writing the tile-state array to `CT0QMA`/`CT0QMS`, then `CT0QBA` (begin) and `CT0QEA` (**GO**). (2) A
**RENDER** job on CT1: the M3 RCL structure, but its generic per-tile sub-list now runs
`BRANCH_TO_IMPLICIT_TILE_LIST` (set 0) so the render executes the binner's geometry before the tile
store. Clear colour = `CLEAR_RGBA`, so pixels **outside** the triangle read clear and **inside** read
the fragment-shader colour `TRI_RGBA`. The CPU then samples ≥3 interior points (expect `TRI_RGBA`) and
≥3 exterior points (expect `CLEAR_RGBA`) and prints the full sample table.

**The CT0 register offsets (the fabricated-offset trap — verified).** `CT0CS 0x100 · CT0CA 0x110 ·
CT0QBA 0x160 · CT0QEA 0x168 · CT0QMA 0x170 · CT0QMS 0x174`, transcribed VERBATIM from
`drivers/gpu/drm/v3d/v3d_regs.h` (register offsets are hardware facts). The CT1 side the file already
trusts (`CT1QBA 0x164`/`CT1QEA 0x16c`) is exactly CT0+4 in every case — the same table.

**The CT0 run/never-ran discriminator.** The PI-V3D-7 idiom is extended to CT0 (`ct0_ran`): the BIN CLE
RAN iff `CTRUN` was ever observed (pre/kicked/done) **OR** `CT0CA` advanced INTO `(BA, EA]`; a
never-started CLE has `CTRUN` never seen AND `CT0CA` at `0`/`BA`. Both kicks print a clue line with the
CS/CA triples + `ran=`/`idled=`/`MMU_fault=`, so the attended sitting is decisive per queue.

**The cosmetic mislabel fix (PI-V3D-5 nit).** The M3 clue's `RAN-NO-FAULT` else-branch asserted "store
landed off-target" *unconditionally* — so a **successful** run was still clued as class-B. The verify
now runs before the clue and its result picks the label: a byte-verified store prints **`RAN-OK`**, an
unverified one keeps the genuine `CLASS-B RAN-NO-FAULT`.

**The QPU shaders — the one metal-refinement seam (honestly flagged).** A binned+rendered triangle
needs three QPU programs (coordinate, vertex, fragment). Mesa **compiles** these through its VIR→QPU
backend; it ships no pre-assembled blobs, and QEMU models no V3D, so none of it can be byte-checked
off-metal. Rather than **fabricate** QPU words (the exact class that convicted the PI-V3D-4 MMU
constants and the PI-V3D-7 queue offsets — twice), the programs are built through a packer whose
bit-layout is transcribed from Mesa `src/broadcom/qpu/qpu_pack.c` and **self-checked** against Mesa's
canonical NOP word `0x3c003186bb800000`. The functional bodies are documented NOP skeletons; producing
the verified transform/colour instructions is a real V3D-shader-compile step at the attended sitting.
Everything **around** the shaders — the binning CL, the GL Shader State Record (v42, 36 B) + attribute
record, the vertex data, the CT0/CT1 kicks and discriminators, the implicit-tile-list render, and the
sample-verify — is complete and cited. This is M4's code-complete-prior-to-metal standing.

**Expected boot-P5 lines (metal, BLOCK-UP).** M3 still PASSes; the M4 bin clue shows `CTRUN` latch and
`CT0CA` advance into `(BA,EA]` (`ran=1`); the render clue likewise on CT1; then the sample table. Until
a real shader is aboard the interior samples will read `CLEAR_RGBA` (`MISS`) — that is the expected
partial witness that isolates the shader as the remaining work, not a regression:
```
:: V3D: M4 bin clue — CT0CS pre=0x… kicked=0x…20 done=0x… CT0CA … (in (BA,EA]) … ran=1 idled=1 MMU_fault=0x0 ::
:: V3D: M4 render clue — CT1CS … ran=1 idled=1 MMU_fault=0x0 ::
:: V3D: M4 sample IN  (32,34) = 0x… expect 0x00ffb000 OK|MISS ::
:: V3D: M4 triangle — PASS (…)   (once a verified shader lands)
```
QEMU `raspi4b` still stops at BLOCK-DOWN before any M4 code runs. Packet/register facts: Mesa
`src/broadcom/cle/v3d_packet.xml` (gen 4.2, `min_ver=42`) + `qpu_pack.c` (MIT, lifted with attribution);
kernel `v3d_regs.h` register offsets (hardware facts); ordering per `v3dx_draw.c` / `v3dx_rcl.c`.

### PI-V3D-9 — verified QPU shader bodies + the boot-P5 bin-address / render-refusal fix

Boot-P5 ran PI-V3D-8's M4 scaffolding on metal and produced two clues that reshaped this arc:

```
:: V3D: M4 bin clue    — … CT0CA done=0x200017 (BA=0x200000 EA=0x20001e) ran=1 idled=1 MMU_fault=0x100000 ::
:: V3D: M4 render clue — … CT1CA done=0x1f806a (BA=0x20a000 EA=0x20a06a) ran=0 idled=1 MMU_fault=0x101000 ::  (all 6 samples = 0x55555555 arena poison)
```

Two defects, both fixed here (M3 clear-job stayed **RAN-OK** throughout — the MMU/arena base machinery
was never in doubt):

1. **Bin PT_INVALID (the address fault).** The base wrote the 192-byte tile-**state** region into
   `CT0QMA/CT0QMS` as if it were the tile-**allocation** pool, and never programmed `CT0QTS`. Per Linux
   `v3d_sched.c::v3d_bin_job_run` the three are distinct: `CT0QMA/QMS` = the tile-allocation memory the
   binner grows per-tile lists into, `CT0QTS` (ENABLE = BIT(1), offset `0x15c`) = the tile-state array.
   A 192-byte "pool" overflowed on the first triangle and the binner walked off into an unmapped page →
   `PT_INVALID` (bit 20), `CT0CA` halted mid-list. Fixed: `CT0QMA/QMS` ← `OFF_BIN_TILEALLOC`/32 KiB,
   `CT0QTS` ← tile-state `| ENABLE`; all three bounds-checked into the arena.
2. **Render refused to start.** `CT1` never latched `CTRUN` (ran=0, `CT1CA` parked at M3's end) while the
   MMU still carried the latched bin fault (`0x101000` = PT_INVALID + WRITE_VIOLATION) — the abort policy
   holds it sticky and wedges further submissions. Fixed by clearing the MMU fault latch between bin and
   render with the exact Linux `v3d_irq.c` idiom (read `V3D_MMU_CTL`, write it back — the fault bits are
   write-1-to-clear, config bits preserved), plus a `CTRUN` decode on the render clue so a future refusal
   is unambiguous. With defect 1 fixed no fault is latched, so this is belt-and-suspenders.

**The shader bodies — from NOP skeletons to verified QPU (the arc's named mission).** The three programs
(coordinate/vertex passthrough, solid-colour fragment) are now real QPU words. Provenance is absolute:
every 64-bit word is emitted by **Mesa's own packer** `v3d_qpu_instr_pack` (ver 42) from an explicit
`struct v3d_qpu_instr`, round-tripped through Mesa's unpacker, and the generator
(`scratchpad/mesa/qpu_gen.c`, links Mesa 26.3.0-devel `qpu_instr.c` + `qpu_pack.c`, MIT) reproduces four
canonical `qpu_disasm.c` vectors bit-exactly as a self-test. No hand-authored bit patterns — the trap
that convicted PI-V3D-4 and PI-V3D-7 is structurally avoided.

Shader-provenance table (every word is Mesa-packer output; disasm is Mesa's own):

| Shader | # words | Program (Mesa emit path) | Word encoding verified by |
|---|---|---|---|
| Fragment (solid colour → TLB) | 10 | `emit_frag_end` + `vir_emit_tlb_color_write`: 4× `ldunifrf` (rgba→rf0..3), `mov tlbu` passthrough-Z, `vfpack tlbu`/`vfpack tlb` (rgba→f16→TLB), `thrsw`+2 nop | Mesa pack↔unpack round-trip |
| Coordinate (bin) | 13 | `ntq_emit_vpm_read`+`emit_store_output_vs`+`emit_vert_end`: 4× `ldvpmv_in` (attr→rf0..3), `vpmsetup`, 4× `mov vpm` (pos), `vpmwt`, `thrsw`+2 nop | Mesa pack↔unpack round-trip |
| Vertex (render) | 13 | same passthrough body as the coordinate variant | Mesa pack↔unpack round-trip |

Self-test vectors reproduced bit-exactly by the generator: `nop` `0x3c003186bb800000`,
`or rf0,r3,r3;mov vpm,r3` `0x3c002380b6edb000`, `vfpack tlb,r0,r1` `0x3c00318735808000`,
`fadd r1,r1,r5;thrsw` `0x3c20318105829000`.

**Verification level (honest).** Every word's *encoding* is Mesa-verified. What stays the
attended-metal-refinement surface — silicon-tuned quantities QEMU cannot exercise, **not** fabrication —
is: the coordinate viewport transform + exact VPM output layout/segment sizes, the VPM read-offset and
`vpmsetup` values, and the FS colour-channel order + f16 rounding that lands the stored word exactly on
`TRI_RGBA` (`0x00ffb000`). Each such quantity is flagged at its uniform/word in `v3d.rs`. Uniform streams
are wired: FS record uniforms → `[r,g,b,a, Z-config 0xffffff84, colour-config 0xffffff3f]`; CS/VS record
uniforms → the four VPM read-offsets.

**Expected metal flip (attended sitting).** With the bin/render fixes the render now runs and stores;
with the shader bodies aboard the samples flip from `0x55555555` poison to: interior `0x00ffb000` (`OK`)
×3, exterior `CLEAR_RGBA` (`OK`) ×3, and `:: V3D: M4 triangle — PASS ::`. Any residual `MISS` on the
interior isolates the shader geometry/colour-tuning as the remaining metal-refinement, not a regression.

### PI-V3D-10 — the truncated GL_SHADER_STATE packet + the Halt-instead-of-End-of-Rendering render gate

Boot-P6 (capture `pi4-r23s1/cu.usbmodem141402.log`, 2026-07-21) confirmed the PI-V3D-9 fixes held
(M3 RAN-OK; CT0 kicked and ran; latch-clear worked; `MMU DEBUG=0x00000550`) but left two new clues:

```
:: V3D: M4 bin clue — … CT0CA done=0x00200017 (BA=0x00200000 EA=0x0020001e) ran=1 idled=1 MMU_fault=0x100000 ::
:: V3D: MMU fault-latch CLEARED (post-bin) — … VIO_ADDR=0x04841800 VIO_ID=0x00000081 -> CTL=0x00090801 ::
:: V3D: M4 render clue — CT1CS … kicked=0x00000050 (CTRUN=0) … CT1CA done=0x001f806a (BA=0x0020a000 …) ran=0 idled=1 MMU_fault=0x0 ::
```

**Defect 1 — the out-of-arena bin fault was our own next opcode byte.** Decode (facts from Linux
`v3d_irq.c` + `v3d_drv.c`): the violating client is `VIO_ID >> 5` = `0x81 >> 5` = **4 = CLE**
(`{L2T, PTB, PSE, TLB, CLE, TFU, MMU, GMP}` on V3D 4.1+), and `VIO_ADDR` holds the VA right-shifted by
`va_width − 32`, where `va_width = 30 + DEBUG_INFO[7:4]` — boot-P6's `DEBUG=0x550` gives va_width 35,
shift 3, so the true faulting VA = `0x04841800 << 3` = **`0x2420C000`** = `0x24 << 24 | 0x20C000`. The
low bits are exactly the GL Shader State Record (arena+0x1C000 = `0x20C000`); the `0x24` on top is the
opcode of the *following* packet, `VERTEX_ARRAY_PRIMS` (36 = 0x24). Root cause: the `GL_SHADER_STATE`
packet (code 64) was emitted with length **4** — opcode + three payload bytes — but its address field
spans XML bits [5, 31], making the packet **5 bytes**. The CLE consumed `0x24` as the record address's
top byte and fetched the shader record at `0x2420C000` → `PT_INVALID`. (The "POR-shaped garbage" the
brief suspected was our own byte stream.) Fixed: packet length 4 → 5.

**Defect 2 — the render-kick gate was the M3 list's terminator.** `P_END_OF_RENDERING` was defined as
**0 — the Halt opcode** — mislabeled "Mesa END_OF_RENDERING". In `v3d_packet.xml` they are distinct:
code 0 = `Halt`, code **13** = `End of rendering` (`end_render`), and both Mesa drivers
(`v3dx_rcl.c:944`, `v3dvx_cmd_buffer.c:1297`) terminate every RCL with END_OF_RENDERING, never Halt.
END_OF_RENDERING completes the *frame* — the CLE returns to idle and the next queued CT1 job may
dispatch; Halt merely stops the CLE with the frame still open. M3's Halt-terminated list therefore
byte-verified (its store had already landed) but left CT1 wedged: M4's `CT1QEA` write was accepted
(CS `0x50`) yet `CTRUN` never set and `CT1CA` stayed parked at M3's end `0x001f806a`. The P5
"must ack the MMU latch" hypothesis stays refuted — the latch was clear and the refusal persisted.
Fixed: `P_END_OF_RENDERING` 0 → 13 (both the M3 and M4 lists pick it up). Same fabricated-value class
as PI-V3D-4/-7.

Witness upgrade: the fault-latch clear line now self-decodes `VIO_ID`/`VIO_ADDR` into
`(client NAME @ VA 0xXXXX)` using the live `DEBUG_INFO` va-width, so the next sitting reads the true
faulting address directly. Quiet-boot unchanged — the decode prints only inside the existing
fault-latched path. Expected metal flip: bin completes with `MMU_fault=0x0` and `CT0CA=EA`; render
latches `CTRUN` and walks `[BA, EA)`; samples flip from `0x55555555` poison toward the PI-V3D-9
expectations (any residual interior `MISS` isolates shader geometry/colour tuning, per V3D-9).

### References of record

- Register layout: Linux `drivers/gpu/drm/v3d/v3d_regs.h` (hub + core + MMU offsets, field bits).
- Bin-job register programming (PI-V3D-9): Linux `drivers/gpu/drm/v3d/v3d_sched.c` (`v3d_bin_job_run`:
  `CT0QMA/QMS` = tile-alloc pool, `CT0QTS` `| ENABLE` = tile-state) + `v3d_irq.c` (MMU fault clear =
  echo `V3D_MMU_CTL`). Register OFFSETS/bits are hardware facts (GPL-2.0-only header, facts-only).
- QPU shader words (PI-V3D-9): generated by Mesa's own `v3d_qpu_instr_pack` (ver 42) via
  `scratchpad/mesa/qpu_gen.c`; round-tripped + cross-checked against `src/broadcom/qpu/tests/qpu_disasm.c`.
  Emit paths: `src/broadcom/compiler/nir_to_vir.c` (`emit_frag_end`, `vir_emit_tlb_color_write`,
  `ntq_emit_vpm_read`, `emit_store_output_vs`, `emit_vert_end`). **MIT — used with attribution.**
- V3D MMU: Linux `drivers/gpu/drm/v3d/v3d_mmu.c` (flat page table, PTE bits, flush sequence).
- Render-control-list packets: Mesa `src/broadcom/cle/v3d_packet_v33.xml` (4.2 encodings — the
  VC4-era packet numbers/sizes do **not** transfer) + `gen_pack_header.py` (the opcode-byte / bit-offset
  packing convention). **MIT — liftable with attribution** (PI-V3D-6).
- Render-control-list ordering: Mesa `src/gallium/drivers/v3d/v3dx_rcl.c` (`v3dX(emit_rcl)`,
  `emit_render_layer`, `v3d_rcl_emit_generic_per_tile_list`) — the packet sequence PI-V3D-6 follows.
- Binning-list packets + shader/attribute records (PI-V3D-8): Mesa `src/broadcom/cle/v3d_packet.xml`
  (gen 4.2, `min_ver=42` — `TILE_BINNING_MODE_CFG` 120, `START_TILE_BINNING` 6, `VERTEX_ARRAY_PRIMS` 36,
  `GL_SHADER_STATE` 64, `VCM_CACHE_SIZE` 71, `BRANCH_TO_IMPLICIT_TILE_LIST` 21; structs "GL Shader State
  Record" v42 + "GL Shader State Attribute Record"). Ordering per `v3dx_draw.c` (`v3dX(start_binning)`,
  `v3dX(draw_vbo)`). **MIT — liftable with attribution.**
- QPU instruction encoding (PI-V3D-8): Mesa `src/broadcom/qpu/qpu_pack.c` (the `V3D_QPU_*_SHIFT/_MASK`
  field layout; canonical NOP `0x3c003186bb800000`, the packer self-check). **MIT — liftable with
  attribution.** Kernel v3d (GPL-2.0-only) used for register OFFSETS only (hardware facts).
- Structure reference: librerpi/lk-overlay `v3d.c`.
- PM / ASB power sequence (PI-V3D-3): Linux `drivers/soc/bcm/bcm2835-power.c` (`bcm2835_asb_power_on`,
  `bcm2835_asb_control`; `PM_GRAFX`/`PM_V3DRSTN`/`PM_PASSWORD`, `ASB_V3D_{S,M}_CTRL`/`ASB_REQ_STOP`/
  `ASB_ACK`) + `arch/arm/boot/dts/bcm2711.dtsi` (the `pm` node's `pm`/`asb`/`rpivid_asb` reg ranges).

### Gates green

`./arroyo check` both arches (knob on + off); `UNAOS_V3D=1 ./arroyo kernel8-test 43` = **MBENCH PASS
46/46, 0 forbidden, 0 AARCH64 EXCEPTION** (the probe degrades gracefully in QEMU); knob-off
`./arroyo kernel8-test 43` = 46/46; **knob-off `kernel8.img` byte-identical to baseline `03105f0`**
(sha256 recorded in the landing report). Positive V3D verification (power/clock/IDENT live, MMU
program, GPU clear, panel blit) is the **attended Pi sitting** — see `scripts/pi-v3d-bench.md`.

### PI-V3D-11 — the visible graphics battery (M5 gradient → M6 animate → M7 multiprim → M8 blit)

The first triangle is a witness; PI-V3D-11 makes the GPU visibly **work** on glass. Four short stages,
each with a one-line gated serial verdict (`:: V3D: M<stage> PASS/FAIL <counters> ::`) plus an eyeball
verdict at the attended sitting. Everything is **additive** on the M4 scaffold — new arena regions
(`0x21000..0x34000`, above the M4 regions, inside the identity MMU map), new parameterised builders
(`build_shader_record_at`, `build_bin_cl_at`, `build_battery_rcl`) and a shared `kick_bin_render`
that **mirrors** (not modifies) the M4 CT0→CT1 kick idiom, and one call in `bringup` after
`triangle_job`. The M3 clear + M4 triangle stay byte-identical as the head-of-battery regressions.
ATTENDED-METAL-UNVERIFIED throughout (QEMU raspi4b returns at BLOCK-DOWN).

- **M5 gradient triangle** — per-vertex colour varyings (red/green/blue corners) through the QPU
  varying path: interleaved pos+colour vertex data (stride 32), a two-attribute shader record with
  4 FS varyings, a widened 8-word VPM passthrough VS, and an `ldvary`-based FS. New QPU words are
  derived from the PI-V3D-9 Mesa-verified vectors by **single-field surgery only** where the field's
  encoding is corroborated by multiple in-file verified words (SIG values 1/12 corroborate the sig
  map that gives ldvary=8; the ldunifrf.rf0..rf3/rf5 words corroborate the sig-dest addr field; the
  ldvpmv/mov-vpm sequences corroborate WADDR_A/RADDR_A) — the thrice-convicted fabrication class is
  avoided. Honest seam: the raw ldvary A-coefficients are written to the TLB without the
  fmul/fadd(W, C) interpolation evaluation, so the M5 verdict requires three **pairwise-distinct,
  non-clear** interior samples (not colour-exact values); the interpolation math is the flagged
  metal refinement.
- **M6 animated triangle** — 144 rotation frames (24-step precomputed cos/sin table, 6 revolutions)
  + a final identity-pose frame, re-recording the vertex data and re-kicking bin+render per frame at
  ~30 ms (~5 s on glass, blitted live below the M3 slot). Uses the **verified** M4 solid-colour
  shaders untouched. Verdict counts clean frames and ORs per-frame MMU fault bits (a quiet
  `clear_mmu_fault_latch_quiet` keeps the 145-frame loop off the serial log — quiet-boot law), then
  sample-verifies the identity frame (centroid = `TRI_RGBA`, corner = `CLEAR_RGBA`).
- **M7 multi-primitive frame** — a 12-wedge pinwheel (R=0.8) in four colours via **four draws in one
  binning list** (per-draw `GL_SHADER_STATE` + `VERTEX_ARRAY_PRIMS` with first-vertex offsets), each
  draw's shader record pointing at its own FS uniform stream — multi-colour with zero new QPU words.
  Verdict: four mid-wedge samples live (≠ clear, ≠ sentinel; exact colour↔quadrant mapping rides the
  viewport seam) + two rim corners = clear.
- **M8 blit to scanout** — composites the battery target onto the live framebuffer console (bounded
  64×64 slot; the GUI stays usable) and volatile-reads three probe pixels back **from panel memory**,
  comparing against the source — the end-to-end GPU→glass witness.

Stage independence: a FAIL prints its verdict and the battery continues (every stage is a witness the
sitting wants). SError drains bracket each stage's kick window, same as M3/M4.

## PI-USB — BCM2711 PCIe root complex + VL805 xHCI attach on the Pi 4 (Arc PI-USB-1)

Every USB-A port on the Raspberry Pi 4 hangs off **one** endpoint: the VIA **VL805** xHCI (PCI
`1106:3483`), which sits behind the BCM2711's single PCIe root complex (`pcie@7d500000`,
ARM-physical `0xFD50_0000` in low-peripheral mode). Bringing USB up therefore means bringing PCIe
up first. `arch/aarch64/piusb.rs` (feature `piusb`, implies `baremetal`) does the whole chain to a
**halted-but-decoding + ports-powered honesty line**; full device enumeration (rings, `ADDRESS_DEVICE`,
HID/storage) is the attended-metal follow-on.

### QEMU can't model this (the by-construction caveat)

QEMU's `raspi4b` machine models **no PCIe root complex**. Everything past the RC identity read runs
**only on real silicon**. The bring-up is therefore correct-**by-construction** against the Linux
references below (the same discipline as **PI-V3D-1** and **ORIN-NET-3**), not QEMU-exercised. Do **not**
treat "no RC in QEMU" as a divergence.

**Census-before-touch (the anti-abort gate).** `build_boot_info` runs in `__rust_boot`, *before*
`kernel_main` installs the exception vectors. The BCM2711 RC aperture (`0xFD50_0000`) is inside the
`boot.rs` L1[3] Device window, so an **absent** read there is an *external abort*, not a translation
fault — and with no vectors installed that abort would kill the boot. (This is why the V3D probe, which
reads `0xFEC0_0000` — a *modeled* container that returns `0` in QEMU — survives, but a bare RC read does
not.) So `piusb::bringup` first does a minimal, self-bounded **flat-device-tree scan** for a `pcie@`
node and returns *before any RC MMIO* if none is present. QEMU raspi4b's DTB has no `pcie@` node → clean
skip; the Pi firmware DTB has `pcie@7d500000` → proceed. The scan touches only the DTB blob (RAM), never
the RC.

### The bring-up chain (`piusb.rs`)

- **M1 — brcmstb RC bring-up.** Absent-RC gate (`RGR1_SW_INIT_1` reads `0`/all-ones ⇒ skip), then the
  Linux `pcie-brcmstb.c` sequence: assert bridge core reset + PERST (`PCIE_RGR1_SW_INIT_1` bits
  INIT_GENERIC|PERST), release the bridge core, power up the serdes (clear `HARD_DEBUG.SERDES_IDDQ`),
  program the **inbound DMA BAR** (`RC_BAR2` → RAM base 0, 4 GiB) and the **outbound MEM window**
  (`CPU_2_PCIE_MEM_WIN0_*`: CPU `0x6_0000_0000` decodes PCIe `0xC000_0000`, 1 GiB — the canonical Pi 4
  `ranges`), deassert PERST, and **poll link-up** (`PCIE_MISC_PCIE_STATUS` PHYLINKUP|DL_ACTIVE) with a
  finite ~100 ms backstop. *(PIUSB-3, boot-P1 fix)* The two outbound-window register groups map **opposite**
  address spaces and must not be crossed: `WIN0_LO`/`WIN0_HI` hold the **PCIe-side** target address the
  window translates TO (`0xC000_0000`), while `BASE_LIMIT` + `BASE_HI` + `LIMIT_HI` hold the **CPU-side**
  address range the RC MATCHES against (`0x6_0000_0000 .. 0x6_3FFF_FFFF`, in 1 MiB units — `0x6000` MiB, so
  the high MiB-bits carry bit 34 into `BASE_HI`/`LIMIT_HI`, shifted right 12). boot-P1 had these swapped
  (CPU base in `WIN0_LO/HI`, PCIe range in `BASE_LIMIT`), so the RC never claimed `0x6_0000_0000` and the
  CAP read returned the master-abort fill `0xdeaddead`. Every window register (outbound five + `RC_BAR2`
  pair) is now **read back and witnessed** in the boot log (the ORIN readback ritual) with a `WIN0 armed:
  YES/NO` verdict line.
  An honest link-DOWN says so and returns — never a hang. Reads the root-port
  identity (expect Broadcom `0x14e4`) from RC config space.
- **M2 — VL805 enumeration.** Child config via the brcmstb `EXT_CFG_INDEX`/`EXT_CFG_DATA` window (bus 1,
  dev 0, fn 0): verify identity `1106:3483` (poison-rejecting), read class (expect `0c/03/30` USB xHCI).
  *(PIUSB-4, boot-P2 — superseded by PIUSB-15 below; the notify-first order was reversed after boot-P25)*
  PIUSB-4 issued the **`NOTIFY_XHCI_RESET`** mailbox (tag `0x00030058`,
  `dev_addr = 0x0010_0000` = `(bus1<<20)|(dev0<<15)|(fn0<<12)`) **FIRST**, then sized + assigned BAR0 +
  enabled decode — on the theory the reload wipes config space. **PIUSB-15 reverses this:** BAR0 is now
  assigned + MMIO-verified BEFORE the notify (boot-P25 showed the fw push needs a live BAR); see the
  PIUSB-15 entry. The historical PIUSB-4 rationale is retained below for the record. The notify makes the VideoCore firmware (re)load the VL805 firmware,
  which **resets the VL805's PCI config space** — BAR0 and COMMAND revert to power-on defaults. boot-P2 had
  the arm CPU-side window correct (`WIN0 armed: YES`) yet still read `0xdeaddead`, because the old order
  assigned BAR0 + enabled COMMAND and only *then* issued the notify, so the firmware reload wiped both and
  the VL805 decoded at BAR=0 (not PCIe `0xC000_0000`) → master-abort fill device-side. Linux avoids this by
  running the VL805 firmware load as a `DECLARE_PCI_FIXUP_HEADER` — *before* PCI-core resource assignment;
  we mirror that order. After the notify (+settle) the device identity is **re-read** (mailbox SUCCESS ≠
  firmware running — the config re-read is the proof), then the **BAR-sizing ritual** on BAR0 (all-ones
  probe + **immediate restore** — the ORIN-NET-3 pattern), BAR0 assigned to the outbound window's PCIe base
  with **`[0x14]` written explicitly (=0)** and **both dwords read back + witnessed**, MEM decode +
  bus-master enabled with **COMMAND read back + witnessed**. Three witness layers (BAR dwords / post-notify
  survival / COMMAND) name the failing layer if the wall persists.
- **M3 — xHCI attach.** Map the outbound window Device-nGnRnE via `boot::map_device_1gib` (one L1 block
  for CPU `0x6_0000_0000`; the **only** new page-table write this arc makes — outside `build_l1`'s fixed
  0–4 GiB map, reachable under the 36-bit IPS / 39-bit VA). Read `CAPLENGTH`/`HCIVERSION`/`HCSPARAMS1`
  (poison-rejecting), attach the shared `drivers/xhci` in **polled** mode (`xhci::init` = halt + HCRST +
  CNR wait — heap-free, no ring allocation), set `PORTSC.PP` on each root port, and **stop** at the
  honesty line. This is the JB2b platform-attach pattern (`xusb_tegra.rs`) adapted to a PCIe-BAR base.
  *(PIUSB-4)* The first CAP read is a **bounded settle+retry** (up to 8 tries, 5 ms apart — the ORIN
  readback-ritual idiom) so a just-enabled decode path that answers a few cycles late is not misread as
  poison; a still-poisoned read after the budget is an honest fail-closed, never a hang.

### PIUSB-5 — pre-reset reference dump (the boot-P3 wall)

boot-P3 **refuted all three PIUSB-4 hypotheses by their own witnesses**: notify-first ordering held
(`post-NOTIFY cfg[0x00]` live — device survived), `BAR0 [0x10]=0xc0000004 → LATCHED`, `COMMAND=0x0146 →
DECODE ENABLED`, `WIN0 armed: YES` — and the CAP read at CPU `0x6_0000_0000` was **still `0xdeaddead`
after 8 tries**. Config cycles reach the device; memory cycles vanish. Yet the ROM boot spew shows the
**VideoCore firmware itself reading this xHC** (`xHC ver: 256 HCS: 05000420`) moments before we run — a
working configuration provably exists on this silicon. The one state we never inspected is the one the
firmware **left**, because M1's first act (`RGR1_SW_INIT_1 |= INIT_GENERIC|PERST`) destroys it.

- **Reference dump FIRST, reset SECOND** (`dump_firmware_state`, read-only, after the DTB census and
  before M1). Dumps the as-left RC bridge/window state (`RGR1_SW_INIT_1`, `PCIE_STATUS`, bus window,
  `WIN0 LO/HI/BASE_LIMIT/BASE_HI/LIMIT_HI`, `RC_BAR2`). **No register is written.**

### PIUSB-6 — the firmware left the RC in reset: link-down MMIO gate; adopt retired; SCB/RC_BAR2 order fixed (boot-P4)

**boot-P4 delivered the verdict.** The pre-reset dump ran and answered: the VideoCore firmware leaves the
RC **fully in reset** — `RGR1_SW_INIT_1=0x00000003 PCIE_STATUS=0x00000000 (PHYLINKUP=false
DL_ACTIVE=false)`, `WIN0` all-zero, `RC_BAR2` zero, and `fw VL805 cfg: id=0x00000000 — no live child
config`. There is **no firmware-left working decode to adopt** on this platform: the VideoCore tears PCIe
down before handoff; its working config exists only during firmware runtime. Three PIUSB-6 changes follow.

- **Adopt-don't-reset is RETIRED.** The adopt branch, its `UNAOS_PIUSB_ADOPT` knob, `adopt_ensure_decode`,
  and the `decode_fw_win0_cpu_base` WIN0 decode are removed. The dump is kept **only** as a one-boot-proven
  read-only record; the bring-up always takes the reset path.
- **Never MMIO a link-down RC (the boot-P4 hazard).** The original dump went on to CAP-read the outbound
  window even with the link down. An MMIO into a link-down RC does **not** fault — it **stalls the CPU on
  the bus** for a pathologically long time (boot-P4 looked frozen; a power-cycled rerun eventually returned
  `0x0`). `dump_firmware_state` now **hard-gates on `PHYLINKUP && DL_ACTIVE`**: it reads only the RC's own
  register block, and if the link is down it witnesses the RC claim regs and returns with
  `fw left RC in reset — nothing to adopt/probe …` — **no** child-config or CAP MMIO. The post-bring-up CAP
  path (`m3_attach_xhci`) carries the same belt gate (refuses the probe if the link dropped since M1).
- **SCB0_SIZE / RC_BAR2 ordering — FIXED (now the live wall hypothesis).** `witness_rc_cpu_claim` flagged
  that M1 wrote `RC_BAR2` (a 4 GiB inbound window, size-code `0x11`) with `SCB0_SIZE` left at the
  firmware/reset default — the inbound window sized **ahead of** the SCB (system-cache-bus) window that
  backs it, and the RC will not claim an inbound region larger than its programmed SCB size. M1 step **(d)**
  now sizes `PCIE_MISC_MISC_CTRL.SCB0_SIZE` (bits `[31:27]`) to `0x11` (same `log2(size)-15` encode as the
  ibar size-code — 4 GiB ⇒ `0x11` in **both** fields) **before** programming `RC_BAR2` in step **(e)**,
  read-modify-write preserving every other `MISC_CTRL` bit, with a `MISC_CTRL readback … → SIZED` witness.
  This matches the documented BCM2711 order (facts-only; `pcie-brcmstb.c` is GPL-2.0-only).

**Unclaimed vs master-abort breadcrumb.** A **pre**-bring-up read at `0x6_0000_0000` returns `0x00000000`
(the RC does not yet **claim** that CPU address — unclaimed), whereas a **post**-bring-up read returns
`0xdeaddead` (the RC claims it but **master-aborts** forwarding it downstream). The difference localises
the wall: pre-reset it is the RC's address claim; post-reset it is downstream of the RC (the BAR).

**Write discipline (the review lens).** The arc's writes are confined to the BCM2711 RC register block
(now including the scoped `MISC_CTRL.SCB0_SIZE` RMW) and the VL805's own config/BAR; every BAR-sizing
probe restores its original immediately; the dump is **read-only**; no other device is touched. Every
liveness read rejects both `0xffffffff` (PCIe master-abort / open-bus) and `0xdeadbeef` (firmware fill) as
ABSENT DECODE — the **PI-V3D-1 poison-rejection rule**.

### PIUSB-7 — the wall was memory FORWARDING, not the outbound window (boot-P5/P6)

**boot-P5/P6 handed over a fully green config path and a still-dead memory path.** Every layer the prior
arcs armed reads back correct on metal: `M1: LINK UP (PCIE_STATUS=0x000000b0)`, root port `14e4:2711`,
RP bus window latched, `MISC_CTRL … SCB0_SIZE=0x11 → SIZED`, `WIN0 armed: YES`, `VL805 FOUND
1106:3483` (class `0c/03/30`), `NOTIFY_XHCI_RESET SUCCESS`, `post-NOTIFY cfg[0x00]` live, `BAR0
[0x10]=0xc0000004 → LATCHED`, `COMMAND=0x0146 → DECODE ENABLED` — yet the CAP read at CPU
`0x6_0000_0000` is **still `0xdeaddead` after 8 tries**.

**Hypothesis ranking (PIUSB-7).**
- **(a) Outbound window misprogramming — REFUTED.** The `CPU_2_PCIE_MEM_WIN0` math was re-audited
  register-for-register against Linux `pcie-brcmstb.c brcm_pcie_set_outbound_win`. The masks are
  `BASE_LIMIT_BASE_MASK=0xfff0` (base in `[15:4]`), `BASE_LIMIT_LIMIT_MASK=0xfff00000` (limit in
  `[31:20]`), `high_addr_shift = hweight32(0xfff0) = 12`. Our code writes `(limit_mb<<20)|(base_mb<<4)`
  with `BASE_HI/LIMIT_HI = mb>>12` — **exactly** Linux. The metal readbacks confirm it latched
  (`BASE_LIMIT=0x3ff00000 BASE_HI=0x6 LIMIT_HI=0x6` ⇒ the RC claims CPU `0x6_0000_0000..0x6_3fff_ffff`).
  The outbound window is correct; it is **not** the wall.
- **(b) NOTIFY/PERST ordering — weak.** The device answers config *after* the notify (`post-NOTIFY
  cfg[0x00]` live), so the firmware is loaded enough to respond; a pure *memory*-only abort while config
  works is not explained by firmware-not-running.
- **(c) SSC / L1-substate — weakest.** The link is up and stable and config is clean; not an electrical
  or link-state fault.
- **(d) Root-port bridge MEMORY-forwarding window unprogrammed — CONFIRMED (the fix).** Config and memory
  reach the VL805 by **different gates** in the root-port PCI-to-PCI bridge. Config forwarding is governed
  by the **bus-number** window (config `0x18` — fixed in the R22 sitting-2 arc, which is *why config works*).
  Memory forwarding is governed by the type-1 **Memory Base/Limit** window (config `0x20`) **and** the
  bridge's own **COMMAND Memory-Space-Enable**. Both were still at power-on defaults: Memory Base/Limit
  `0/0` (a base>limit "forward nothing" window for our `0xc0000000` target), RP COMMAND MEM=0. So the
  CPU→PCIe memory TLP is translated by `WIN0` onto bus 0, reaches the root port, and is **dropped** (not
  forwarded to bus 1) → master-abort fill `0xdeaddead`. This is the **exact memory-forwarding analogue**
  of the `0x18` bus-window fix. Linux never hits it because `pci_setup_bridge()` programs the bridge memory
  window from the child bus's assigned resources; we ARE the enumerator, so we program it ourselves.

**The fix (M2, before the M3 memory access).** Right after the `0x18` bus-window write:
- **RP Memory Base/Limit (config `0x20`)** := cover `[0xc0000000, 0xffffffff]` — base A[31:20]=`0xc00`
  in `[15:4]`, limit A[31:20]=`0xfff` in `[31:20]` ⇒ dword `0xfff0c000`, read back + witnessed.
- **Prefetchable-memory window (`0x24`)** := disabled (base>limit; our BAR0 is non-prefetchable MMIO so it
  must ride the `0x20` window), upper-32 base/limit (`0x28`/`0x2c`) := 0.
- **RP COMMAND (config `0x04`)** := MEM + Bus-Master enable (RMW), read back + witnessed — a bridge forwards
  downstream memory only while its own Memory-Space-Enable is set.

All writes stay within the BCM2711 RC register block (RP config is type-1 at `RC_BASE` directly, no
`EXT_CFG` indirection) and the VL805's own config/BAR — no protection weakened, poison-rejection intact.

**The witnesses one metal boot must decide.** Look for, in order: `RP mem window readback [0x20] =
0xfff0c000 → LATCHED`, `RP COMMAND readback = 0x0146 (MEM=1 BusMaster=1) → RP MEM-FORWARDING ENABLED`,
then the CAP first-dword at `0x6_0000_0000`. If PIUSB-7 is right, that CAP read now returns a **live**
xHCI cap dword (`xHCI DECODING: CAPLENGTH=… HCIVERSION=0x0100 …`) instead of `0xdeaddead`, and the
honesty line is reached. If it is still `0xdeaddead` with the two new witnesses green, the wall is
downstream of the bridge (the VL805's own decode / firmware) — hypothesis (b) is re-opened.

**HID follow-on (NOT this arc).** Once CAP decodes, `piusb::enumerate()` (post-heap) already builds
rings + RS=1 and runs the polled pump; the keyboard/mouse **HID report parsing** rides the shared
`drivers/xhci` HID FSM (the JB2b `keyboard_state==3` armed predicate). The follow-on arc needs: a live CAP
(this arc), then a connected device on a powered port to drive `service_enum`/`service_hid_setproto`
through ADDRESS_DEVICE to armed — an attended metal sitting with a real keyboard + mouse plugged in.

### PIUSB-11 — reload the VL805 firmware immediately before every HCRST (boot-P18..P21)

**The wall.** boot-P18..P21 (metal) showed the VL805 hardware alive — CAP regs read real values
(`CAPLENGTH=32 HCIVERSION=0x0100`), `PORTSC` reports real connect status, config space answers — yet
**every operational-register write is dropped**: `USBSTS.CNR` (Controller Not Ready) stays 1 forever
(P20: `USBSTS=0x811`), so CRCR/DCBAAP/ERST/RS never latch and PIUSB-10's spec-mandated CNR wait times
out (~2.5 s budget). The controller is alive but its **internal firmware never booted**.

**Board.** boardrev `d03115` decodes to a **Pi 4B, BCM2711, Sony UK, 8 GB, rev 1.5** (mem nibble
`d`=8 GB; type `0x11`=4B; proc `3`=BCM2711; PCB rev `5`). Rev **≥ 1.4** ⇒ the VL805 has **no dedicated
SPI EEPROM**; its firmware is loaded from the main bootloader EEPROM by the VideoCore, and the mailbox
`NOTIFY_XHCI_RESET` is the **only** way to (re)load it. M1's PERST cycle (a PCIe fundamental reset) is
exactly the "PCI reset [that] resets the VL805 requiring the firmware to be reloaded" that Linux's
`drivers/reset/reset-raspberrypi.c` documents — so after M1 the fw is DOWN.

**The Linux sequence (authoritative).** `drivers/usb/host/xhci-pci.c` `xhci_pci_common_probe()` calls
`reset_control_reset(reset)` as the **first act of probe** — on the Pi 4 that lands in
`rpi_reset_reset()` (`drivers/reset/reset-raspberrypi.c`), which issues `RPI_FIRMWARE_NOTIFY_XHCI_RESET`
with a hardwired `dev_addr = 0x100000` (`PCI_BUS<<20|PCI_SLOT<<15|PCI_FUNC<<12`), checks only the return
code (no fw-already-loaded probe, no dev_addr echo check), then `usleep_range(200,1000)`. **Immediately
after**, `usb_hcd_pci_probe()` → `xhci_gen_setup()` runs the xHCI HCRST. So Linux **reloads the VL805
firmware on every probe, right before every HCRST**.

**Our bug vs Linux.** We issued a single early NOTIFY (M2, pre-heap) then HCRST'd the controller
**twice with no intervening NOTIFY** — M3 (pre-heap) and `enumerate()` (post-heap, **seconds** later
after heap/AP/eMMC bring-up). A controller whose firmware is not running when HCRST completes wedges
`CNR=1`. Fix: `notify_before_reset()` re-issues the mailbox NOTIFY immediately before each halt+HCRST
(M3 + enumerate), settles (≥ Linux's 200 µs–1 ms), then **re-asserts the VL805 decode path**
(`BAR0 = OUTBOUND_PCIE_BASE` + MEM/BM) because the fw reload resets config space (PIUSB-4). PIUSB-10's
CNR wait stays the verdict gate; `mailbox::notify_xhci_reset` now returns `(ok, echo)` so each boot
logs `NOTIFY (pre-reset, …) rc=… echo=…`. In-lane: `piusb.rs` + `mailbox.rs`; `drivers/xhci` untouched.

**Metal expectation.** CNR clears after the re-timed NOTIFY → real op-register readbacks → enable-slot →
keyboard. QEMU raspi4b models no PCIe RC, so both new paths sit behind the DTB-census honesty-line gate
(clean skip, byte-identity preserved).

### Byte-identity call sites

`piusb::bringup(dtb)` is called at the **end of `build_boot_info`** (with the DTB in hand); the map
helper is at **end-of-`boot.rs`**; the mailbox `NOTIFY_XHCI_RESET` tag/fn are gated additions. Each
sits where its gated insertion shifts **no** panic-location line numbers in baseline code — the knob-off
byte-identity guarantee (the V3D-call-site lesson).

### References of record

- brcmstb PCIe RC: Linux `drivers/pci/controller/pcie-brcmstb.c` (bridge sw-init/reset, `HARD_DEBUG`
  serdes power-up, `PCIE_MISC_PCIE_STATUS` link bits, `CPU_2_PCIE_MEM_WIN0` outbound window, `RC_BAR2`
  inbound window, `EXT_CFG_INDEX`/`EXT_CFG_DATA` child config). BCM2711 register offsets.
- VL805 firmware reset: the RPi firmware `NOTIFY_XHCI_RESET` mailbox tag (`0x00030058`).
- xHCI attach: the shared `drivers/xhci`, polled-aarch64 (the JB2b pattern, `arch/aarch64/xusb_tegra.rs`).

### Gates green

`./arroyo check` both arches; knob-off `./arroyo kernel8-test` = 0 FAIL and **`kernel8.img`
byte-identical to baseline** (sha256 in the landing report); knob-on `UNAOS_PIUSB=1 ./arroyo kernel8-test`
= 0 FAIL, DTB-census graceful skip, full suite reached (no pre-vector abort); `./arroyo test-arm 22`,
`UNAOS_GICV3=1 ./arroyo test-arm 40`, `./arroyo test 22` all unregressed. Positive verification (RC link
up, VL805 `1106:3483` found, BAR sized, xHCI decoding, ports powered) is the **attended Pi sitting** —
see `scripts/pi-usb1-bench.md`.

### PIUSB-15 — assign + MMIO-verify BAR0 BEFORE NOTIFY; the PIUSB-4 order is reversed (boot-P25)

**The confounder.** PIUSB-4 ruled "NOTIFY first, BAR after — the fw reload wipes config space, so
assigning before is pointless." boot-P25 (PIUSB-14's real boundary capture) refutes that ruling, and
since it predates the PIUSB-7 RP mem window + this boundary data it is **not binding**:

- At NOTIFY time the VL805 `BAR0 = [0x00000004 0x00000000]` — **UNASSIGNED** (the prior code deferred BAR
  assignment until after the notify).
- The VC nonetheless **reached the device and set VL805 `COMMAND` MEM+BM itself** (`0x0000 → 0x0146`), so
  the config-forwarding path was live at notify time — yet BAR0 stayed unassigned and `USBSTS.CNR` stayed
  1 through the full wait. The controller was **never loaded**.
- M3-MMIO `CAP[0]=0x01000020 USBSTS=0x00000801` unchanged across the notify — the load never touched the
  controller.

**Derived conclusion (acted on).** The VC's fw-load path writes the VL805 firmware image **through the
device's BAR0** (an MMIO push). With BAR0 unassigned there is no address to push through, so the handler
enables `COMMAND` and exits **without loading**. In Linux, PCI enumeration assigns the VL805's BAR0
**before** `rpi_firmware_init_vl805`'s NOTIFY fires. We are the enumerator, so M2 now mirrors that order:
**size + assign BAR0** into the RP mem window, **enable MEM+BM**, **verify an MMIO `CAP[0]` read decodes**
through the new BAR (the xHCI capability registers are hardware-fixed and decode as soon as BAR0+MEM are
set — CNR tracks fw readiness separately), and **only then** issue `NOTIFY_XHCI_RESET`. After the notify a
**BAR0-retention witness** compares the assigned value against the post-notify read; if the load reverted
config space, `reassert_vl805_decode()` re-programs BAR0+COMMAND (the PIUSB-4 concern kept as a witness,
not a reason to defer). The M3 pre-HCRST NOTIFY re-issue already runs with BAR0 assigned (M2) and after
its own CAP verify, so it needs no reorder. One authoritative BAR-assignment path; PIUSB-10's CNR wait
stays the verdict gate. In-lane: `piusb.rs` only; `drivers/xhci` + `mailbox.rs` untouched.

**Metal discrimination (next boot).** (a) `CAP[0]` LIVE pre-NOTIFY + CNR clears → the load ran through
the BAR; PIUSB-13's `[enum]` walks the keyboard. (b) BAR0 changed across NOTIFY + re-program + CNR clears
→ same, load reverts config space (retention witness names it). (c) BAR0 assigned + `CAP[0]` MMIO-verified
at notify time + CNR still 1 → the load path is **not** BAR-MMIO (next theory: the VC uses its own
translation/DMA for the push) — report, do not flail. QEMU raspi4b models no PCIe RC, so the whole path
sits behind the DTB-census honesty-line gate (clean skip, byte-identity preserved).

### PIUSB-17 — align the M1 PERST reset to Linux `brcm_pcie_start_link` (the device-ready window)

**What the P21–P27 metal set closed, and what it left.** By P27, PIUSB-15's discrimination outcome **(c)**
had fired on silicon: BAR0 assigned, `COMMAND` MEM+BM set, an MMIO `CAP[0]=0x01000020` read LIVE through the
BAR *before* NOTIFY, the `NOTIFY_XHCI_RESET` tag **honoured** (`tag_code` bit31 set, echo 0) — yet
`USBSTS.CNR` never clears and `USBCMD.HCRST` never completes. The controller accepts every MMIO read (PCIe
core alive) but its firmware state machine never runs (8051 dead). Every mailbox/BAR/firmware-blob theory is
refuted: stock RPi OS on this same board makes USB work, Linux cold-builds the same RC (VideoCore leaves it
in reset there too) and Linux's NOTIFY load works. So the delta is strictly between our cold-build+NOTIFY
sequence and Linux's — a **null-hypothesis, our-sequence** search.

**The verified Linux ordering (facts of record).**
- The VL805 firmware load is `rpi_firmware_init_vl805(pdev)`, called from `quirk_usb_early_handoff` in
  `drivers/usb/host/pci-quirks.c`, registered `DECLARE_PCI_FIXUP_CLASS_FINAL(…, PCI_CLASS_SERIAL_USB, 8, …)`.
  A **FINAL** class fixup runs at `pci_bus_add_device`, i.e. **after** PCI resource/BAR assignment. So Linux
  issues NOTIFY with the VL805's BAR0 **already assigned** — **PIUSB-15's central assumption survives**
  (BAR-assigned-then-NOTIFY is Linux's order, not an inversion). `dev_addr = (bus<<20)|(slot<<15)|(func<<12)`
  = `0x100000` for bus1/dev0/fn0 — our `VL805_DEV_ADDR` matches exactly.
- The delta is in **M1's PERST reset timing**. Linux `pcie-brcmstb.c` does, in `brcm_pcie_setup`:
  `bridge_sw_init_set(1)` → `perst_set(1)` → `usleep_range(100,200)` → `bridge_sw_init_set(0)` → clear
  `HARD_DEBUG.SERDES_IDDQ` + `usleep_range(100,200)` → configure windows; then in `brcm_pcie_start_link`:
  `perst_set(0)` → **`msleep(PCIE_RESET_CONFIG_WAIT_MS)` = 100 ms unconditionally** → only THEN poll
  PHYLINKUP/DL_ACTIVE (every 5 ms, up to ~500 ms). Our prior M1 deasserted PERST and **polled link-up
  immediately**, then pressed straight into M2 (config → NOTIFY) the instant `DL_ACTIVE` flipped. The PCIe
  CEM `T_PVPERL` / device-ready window is exactly this 100 ms: the VL805 PCIe core trains the link in a few
  ms, but its 8051 firmware engine needs the full fundamental-reset recovery before it can be reset/loaded
  and clear CNR. **link-trained ≠ device-ready** — we were touching the controller while the 8051 was still
  in reset, which is precisely the "MMIO live, state machine dead" signature.

**The change (M1 only, in-lane `piusb.rs`).** (1) Split the assert into Linux's two-step order —
`RGR1_SW_INIT_1 |= INIT_GENERIC` then `|= PERST` as distinct writes (was one combined write). (2) After
deasserting PERST, a **mandatory fixed `settle_ms(100)` before any link poll or downstream access**
(`PERST_DEASSERT_SETTLE_MS`, = Linux `PCIE_RESET_CONFIG_WAIT_MS`), then poll link-up on our existing bounded
budget on top of it. Every existing witness is preserved; M2's `settle_ms(100)` pre-config-read is unchanged
(now stacked after the M1 window, giving the 8051 a Linux-comparable total before NOTIFY). No protection
weakened, no file outside the lane touched.

**Expected witnesses + one-boot discrimination.**
- New: `PIUSB-17: waited 100 ms post-PERST-deassert BEFORE link poll …` and, on link-up,
  `M1: LINK UP … N ms after PERST-deassert (fixed settle 100 ms + M ms of polling)`.
- **(d) delta was the premature access** → after the fixed settle, HCRST completes / CNR clears (PIUSB-10
  gate), PIUSB-13's `[enum]` observer walks the keyboard. The `N ms after PERST-deassert` line shows the
  link was already up when the settle expired (M≈0), i.e. the wall was device-readiness timing, not link
  training.
- **CNR still 1 after the aligned reset** → M1 timing is not the delta either; the remaining candidates are
  link speed/width training state at NOTIFY (candidate 3) and the VC-side push mechanism (outcome (c)'s
  "the VC uses its own translation/DMA, not our BAR"). Report, do not flail.

QEMU raspi4b models no PCIe RC, so this whole M1 path sits behind the DTB-census honesty-line gate — the
QEMU regression is byte-behaviour-identical (census-skip, graceful degradation, full U-arc PASS chain);
the change is exercised only at an attended metal sitting.

### PIUSB-18 — the RC inbound (SCB) master was disabled: firmware fetch had no SDRAM path (boot-P28)

**The P27–P28 transition: PERST settle refuted, true wall found.** P27 landed PIUSB-17 (the 100 ms PERST-deassert settle) on metal. P28 boot showed **LINK UP 115 ms post-deassert** (the M1 settle worked; link was not the wall), yet the root issue persisted: **`USBSTS.CNR` never cleared, `NOTIFY_XHCI_RESET` honoured but the VL805 8051 state machine never ran** — the same "MMIO live, firmware dead" signature as P27. This refutes the PERST-deassert timing as the sole cause; the delta must lie elsewhere in the cold-build → NOTIFY sequence.

**The metal divergence from Linux `pcie-brcmstb`.** Every PIUSB-17 hypothesis target (M1 PERST order, deassertion settle, link training state at NOTIFY) survives P28. A register audit of `MISC_CTRL` (the RC bridge's inbound and outbound window controls) between cold-build and M2 (pre-NOTIFY readback) found a critical divergence: our MISC_CTRL readback yields `0x88000000`, which decodes as:

- Bits [31:24] = `0x88` → **SCB0 inbound window is SIZED** (not disabled)
- Bit 12 (`SCB_ACCESS_EN`) = **CLEAR** → **the RC inbound master is disabled**

The **inbound window (SCB path) is the VideoCore firmware's DMA path to system SDRAM** — it fetches the VL805 firmware blob from SDRAM at cold-build time via the RC's inbound-master interface. With `SCB_ACCESS_EN` clear, that DMA path is gated; the VC firmware load attempt stalls waiting for the fetch to complete, the NOTIFY response does not propagate back through the firmware state machine, and the VL805 8051 never starts. This is consistent with every P28 witness: the notify is honoured (mailbox core acknowledges), MMIO succeeds (PCIe core is live), but the controller state machine never runs (firmware fetch hit the closed gate).

**Root-cause candidate (untested on metal; P29 decides).** The Linux `pcie-brcmstb` driver (`drivers/pci/controller/pcie-brcmstb.c`, `brcm_pcie_setup`) sets `MISC_CTRL.SCB_ACCESS_EN` and two related fields during the RC power-on sequence; our cold-build omits these. The fix candidate sets:

- **`SCB_ACCESS_EN` (bit 12)** — enable the RC inbound master
- **`CFG_READ_UR_MODE` (bits 1:0 = 0x2)** — configuration reads return completion status per PCIe spec (mirrors Linux)
- **`MISC_CTRL` byte-order / burst fields** — Linux sets inbound burst to 128 B

Refutation chain (facts of record): NOTIFY echo (P24, mailbox core alive) → BAR-MMIO load (P26, RC PCIe core alive) → stale pftf firmware (P27, recovered via Linux blob) → **PERST settle (P28, link-trained 115 ms post-deassert, NOTIFY still honoured, 8051 still dead)** → surviving: inbound SCB path (P29 test gate). The VC's firmware fetch from SDRAM rides the RC inbound window; the window gate is the last untested link in the cold-build → firmware-load chain.

### PIUSB-19 — link Gen2 x1 trained on both sides at LNKCAP max (boot-P29)

**The P28–P29 transition: SCB_ACCESS_EN refuted; CNR wall stands.** P29 landed PIUSB-18's fix (enable RC inbound master via `SCB_ACCESS_EN=1` in `MISC_CTRL`), and the VL805 firmware **booted for the FIRST TIME on UnaOS**. Metal confirms: `MISC_CTRL` readback `0x88003000` with `SCB_ACCESS_EN=1` active. The boot progressed past firmware init and into xHCI decoding — `USBSTS` reads `0x11` (halted-but-decoding), and the Max Ports field decodes correctly (5 ports from the VL805 device). However, the wall persists: port-1 walks to enable-slot, but the command never completes. The firmware loaded, the controller is parsing commands, yet command execution stalls.

**Link training on both sides.** The xHCI controller began decoding and issued device notifications. A link trained to **Gen2 x1 on both sides at LNKCAP maximum** — the RC reports the capability, and the device negotiated the trained width. No link-geometry divergence; the speed/width are consistent and optimal.

### PIUSB-20 — enable-slot command fetched (CRR=1) but no completion event posts (boot-P30)

**The P29–P30 transition: CNR wall re-scoped.** P30 probes deeper into the command-execution stall with serial capture + xHCI register read-outs. The `USBCMD.HCRST` bit-write followed by the typical `USBSTS.CNR` poll reached completion only **after the HCRST driver issued the second reset** (watchdog ×3 before timing out). However, the real blocker re-emerges in the ring walk: after enable-slot is posted to the command ring, `CRR` (Command Ring Running, USBCMD bit 3) **readback is 1** — the hardware fetched the command — but the completion event **never posts to the event ring**. The `ERDP` (Event Ring Dequeue Pointer) stays unchanged and the interrupter status (`USBSTS[3] = EINT`) never fires. The command was fetched but its result never populated the ring.

**Wall re-scoped to shared xhci interrupter/event path.** The enable-slot command executing (CRR=1 proves fetch) yet no completion-event emission refutes the ring architecture itself and points to a shared xhci block: event-ring buffer write-back, interrupter configuration (IMOD, ring base, size), or the completion-event generation logic tied to the interrupter. `RC_BAR2` 4 GiB @ address 0 is programmed and readback-verified; the CPU can read MMIO through it. **This is not a region-mapping defect.** The surviving candidate is the event ring's interrupt delivery or the command's write-back coherence (GPU cache or PCIe write-merge behavior on the inbound path).

### PIUSB-21 — in flight in shared drivers/xhci (x86 MISSION gate mandatory)

The interrupter/event path shares code with the x86 xHCI driver (`drivers/xhci/mod.rs`). Fixing the event-ring or interrupter setup in this shared block must pass **both** the x86 MISSION gate *and* the Pi 4 metal (P31 sitting) to unblock forward motion. The defect signature — command fetched, no completion-event delivery — indicates a coherency or write-ordering issue in shared xhci logic rather than Pi-side initialization. PIUSB-21 is deferred to a shared-driver fix arc with full x86 coverage.

## PI-USB-2 — from the honesty line to device enumeration on the VL805 (Arc PI-USB-2)

Rung 1 stopped the VL805 xHCI at "halted-but-decoding + ports powered". Rung 2 adds the **DMA-side
bring-up + polled device enumeration**: it programs the controller's rings/DCBAA/interrupter (which need
the heap), runs it (RS=1), and lets the shared `drivers/xhci` driver walk whatever is plugged
(keyboard/mouse/storage) to per-device identity lines, arming a HID keyboard where present (the JB2b
keyboard pattern). Reuses the shared driver's polled-attach machinery verbatim — **zero `drivers/xhci`
core edits**.

### M1 encoding adjudication (`encode_ibar_size`) — the mandatory gate, resolved

The rung-1 lens flagged the `RC_BAR2` inbound-window size code as **0x11-vs-0x20 unresolved**. Rung 2
resolves it against the Linux programming model. `drivers/pci/controller/pcie-brcmstb.c`'s
`brcm_pcie_encode_ibar_size(u64 size)` maps a **byte size** to the 5-bit size field
(`PCIE_MISC_RC_BAR2_CONFIG_LO_SIZE_MASK = 0x1f`, bits `[4:0]` of `CONFIG_LO`) by branch on `ilog2(size)`:

```
log2 in [12,15]  (4 KiB .. 32 KiB)   -> (log2 - 12) + 0x1c
log2 in [16,35]  (64 KiB .. 32 GiB)  -> log2 - 15
otherwise                             -> 0 (disabled)
```

A 4 GiB inbound window is `size = 2^32`, so `log2 = 32`, which lands in the **[16,35]** branch:
`code = 32 - 15 = 17 = 0x11`. **So `0x11` is CORRECT for a 4 GiB window**; the alternative `0x20`
(`= 32` decimal, the raw `log2`) is out of the field's meaning and **WRONG**. The rung-1 constant
`RC_BAR2_SIZE_4G = 0x11` is right and is **unchanged** — the comment at `piusb.rs` step (e) now states this
source-derived rule verbatim. (The full `CONFIG_LO` value written is `(RAM base low 32b) | 0x11`; with RAM
base 0 that is `0x11`, and `CONFIG_HI = 0`.)

### The whole-RAM inbound window — the no-IOMMU DMA threat (carried forward)

`RC_BAR2` maps the PCIe inbound window to **system RAM base 0, 4 GiB** — the entire address space a
bus-master device can DMA into, with the Pi 4 having **no IOMMU** in this path. Once bus-master is enabled
(M2) and the controller is running (rung-2 M3), the VL805 (and anything behind its USB ports, via the
xHCI's scatter-gather) can read/write **any** physical RAM the rings point it at. This is the standing
threat of record for the Pi USB path: the safety here is that the driver programs only its own
heap-allocated, identity-mapped ring/DCBAA/buffer structures as DMA targets, and every liveness read is
poison-rejecting — but there is **no hardware translation/containment** backstopping a driver bug. A
future IOMMU/least-privilege inbound window is the hardening item (tracked in the landing report).

### The DMA-side chain (`piusb::enumerate`, post-heap)

- **Handoff.** Rung-1 `bringup` (pre-heap, in `build_boot_info`) reaches the honesty line and stashes the
  decoding CPU-side xHCI base + a ready flag in two module statics. `enumerate()` (post-heap, on the BSP in
  `kernel_main`) reads them; if the honesty line was never reached (QEMU census-skip, link-down, BAR
  mismatch) it says so and returns — the **exact rung-1 graceful-degradation carried one rung forward**
  (QEMU never builds a ring).
- **PORTSC PED-mask robustness nit (M2).** The rung-1 port-power RMW masked off the RW1C change bits before
  OR-ing in `PP`. Rung 2 also masks **PED** (Port Enabled/Disabled, bit 1): PED is RW1CS — writing it back
  as 1 *disables* the port. On a warm/already-enabled port a naive RMW would tear the port's own enable
  down. Masking PED off makes "power on" disturb nothing (hardware sets PED itself on a successful reset).
- **Rings + RS=1 (M3).** `xhci::init` (halt + HCRST + CNR wait — this is **OUR** freshly-reset controller,
  so the plain reset path, **not** the inherited-controller no-HCRST/CRCR takeover the Orin uses), then
  `XhciController::new` + seat `COMMAND_RING`/`EVENT_RING`/`ERST_TABLE` + `init_interrupter` /
  `init_pointers` / `start()`. Then a **bounded** polled-enumeration pump (`poll_events` + `service_hubs` +
  `service_hid_setproto` + `service_slot_disposal` + `service_enum` + `service_storage`), exiting early at
  keyboard-ARMED (plus a short storage settle) or a ~30 s worst-case backstop. Per-device identity lines
  (`port_slot_summary` + `usb_summary`) are printed so the boot's serial names the topology it reached.

### Byte-identity — the rung-2 call-site reality

Rung 1's call sites were chosen to shift **no** panic-location line numbers (end-of-function / end-of-file),
giving strict byte-identity. Rung 2's `enumerate()` **must** be called post-heap from inside `kernel_main`
(the heap + BSP context live only there), and **any** insertion into `kernel_main` shifts the source lines
of every item below it. The knob-off `kernel8.img` therefore differs from baseline by **exactly one byte**:
the `core::panic::Location.line` u32 of an *unrelated* `assert!` in `input_service` (`1840 -> 1848`, +8 for
the 8-line gated insertion). **All machine code and data are identical** — the delta is a single embedded
source-line number, not any code or behavior. Knob-off, `piusb::enumerate` compiles out entirely and the
full kernel8 battery is 0 FAIL. (Verified: `cmp -l baseline mine` = 1 byte at the `Location.line` field.)

### Expected metal chain (attended Pi sitting)

```
RC link up -> VL805 1106:3483 found -> BAR0 sized + assigned -> xHCI DECODING (CAPLENGTH/HCIVERSION) ->
ports powered -> [rung 2] rings+interrupter, RS=1 -> port connect(s) -> ADDRESS_DEVICE -> device identity
line(s) -> keyboard ARMED (if a HID keyboard is plugged)
```

### Gates green

`./arroyo check` both arches, knob on **and** off; knob-off `./arroyo kernel8-test` = 0 FAIL (full 35 s
battery: K3-mount `w=0x1ff`, CAPSTONE 6/6) with the 1-byte panic-`Location` delta above (functional
byte-identity); knob-on `UNAOS_PIUSB=1 ./arroyo kernel8-test` = 0 FAIL with **both** graceful census-skip
lines (`bringup` DTB-skip + `enumerate` honesty-line-not-reached skip — the DMA-side path census-skips in
QEMU exactly as rung 1 does); `./arroyo test-arm 22`, `UNAOS_GICV3=1 ./arroyo test-arm 40`, `./arroyo test
22` all unregressed. Positive verification (rings/RS=1, live device enumeration, keyboard armed) is the
attended Pi sitting — see the rung-2 runbook in `scripts/pi-usb1-bench.md`.

### PIUSB-29 → PIUSB-30 — off the panel-critical path, but ON the boot core

**PIUSB-29** moved the whole bring-up (`bringup_inner`'s brcmstb RC reset/PERST/CNR settle **plus**
`enumerate`) out of the boot-critical path into `piusb::bringup_task`, spawned via `spawn_auto` onto a
**secondary core** so `kernel_main` reached the GUI/panel without freezing at the square for seconds.

**Metal P39 (hw-pi4@3329bcfd) regression:** on real BCM2711 silicon the async task **stalled right
after the DTB census line** — it printed the async-start, `PI-USB-1 bring-up starting`, and `DTB census:
… proceeding to RC bring-up` witnesses, then produced nothing more; the controller was never published,
`usb_pump` idled forever (`[usb26] pump pass … idle controller` repeating), and keyboard/mouse never
armed. Boot was otherwise healthy. The prior synchronous boot (P38, `45c…`) had working USB. Root cause:
the RC/VL805 attach + the **VideoCore mailbox singleton** it drives (M2's `NOTIFY_XHCI_RESET`) plus
`boot::map_device_1gib` are all metal-proven **only in the boot core's single-threaded, pre-GUI context**
(`map_device_1gib` is even documented "single-threaded boot-time use, pre-SMP, no cross-core BBM
concern"). Running that sequence on an AP, concurrently with the live GUI/render/input tasks, is not the
proven context and wedges. QEMU cannot reproduce it (raspi4b models no PCIe RC → the census-skip fires,
so no real bring-up runs).

**PIUSB-30 fix:** keep the deferral (the panel still unblocks) but retire the AP placement. The
`spawn_auto`-onto-a-secondary-core call is gone; `bringup_task(0)` now runs **synchronously on the BSP**,
deferred to just **after** the GUI/input/render tasks are spawned onto the APs and just **before** the BSP
idles (`hlt_loop`). The APs paint the panel while the boot core does the RC bring-up + enumerate in the
exact P38 single-threaded context. The no-AP / serial-only fallback still brings USB up synchronously at
the original site (it never spawns the GUI tasks and falls through to the shared BSP loop). Witnesses
renamed `piusb30: boot-core bring-up start/done`. Positive verification (rings/RS=1, live enumeration,
keyboard armed) remains the attended Pi sitting; QEMU proves only non-regression (census-skip both ways).

### PIUSB-32 — the deferred-RC-APB-stall diagnostic (power/clock census)

**Metal wall (P39/P40/P41):** with V3D + GENET + the panel live, the FIRST RC APB register read in the
deferred bring-up — `RGR1_SW_INIT_1 @ 0xfd509210` — **hard-stalls the CPU**: the `piusb31` enter line
prints, the exit line never does, with no fault and no timeout (an unbounded bus stall, not the
timeout-guarded mailbox). The SAME read is fine in P38's early (pre-V3D / pre-SMP / pre-panel)
single-threaded context. Mailbox is exonerated (bounded; the wedge precedes any USB mailbox call).

**Order-of-operations differential (what changed between P38 and P40/41, before the RC read):** the ONLY
new mailbox power/clock activity is **V3D bring-up** (`v3d::bringup`, called from `init_framebuffer`):
`set_power_domain(V3D=10, on)` → `set_clock_rate(V3D=5)` → `set_clock_state(V3D=5, on)`. **GENET and the
framebuffer allocation issue NO `SET_POWER`/`SET_CLOCK`** (GENET clocks itself via its own registers). So
V3D's power/clock is the single differential candidate for a shared-PLL-parent perturbation.

**Authoritative DTB fact (refutes the firmware-gating theory):** `bcm2711.dtsi` `pcie@7d500000` carries
**no** `clocks` / `power-domains` / `resets` / `reset-names` property (GENET `@7d580000` likewise). In the
Linux/firmware model the RC's APB register block is **not** behind a firmware-managed power/clock/reset
domain the OS claims — it is expected to be always-clocked. That makes "firmware gated the RC APB clock"
and "V3D toggled a PLL feeding the RC register clock" **unsupported by the device tree**; the null
hypothesis shifts to *our* deferred execution context.

**Instrumentation landed (`power_clock_census`, mailbox-only, timeout-bounded):** read-only
`get_domain_state`/`get_clock_state`/`get_power_state` witnesses (RPi firmware tags `0x00030030` /
`0x00030001` / `0x00020001`) for the candidate ids — V3D power domain **10**, V3D clock **5**, USB-HCD
device **3** (control). Printed as `[piusb32] census(<ctx>): ...` in **both** the early P38-equivalent
context (`bringup`, tail of `build_boot_info`) **and** the deferred stall context (`bringup_inner`, right
before the first RC MMIO). Per brief step 4, a candidate reported **present-but-off** is enabled and
re-witnessed (a no-op on metal where V3D is freshly up — it fires only on a genuine off-when-on). Both
census calls are gated on `dtb_has_pcie`, so QEMU raspi4b (no `pcie@` node) prints nothing — verified.

**P42 decision tree (diff the two `[piusb32]` lines):**
- a candidate whose power/clock **differs** early-vs-deferred ⇒ firmware-owned; the conditional enable
  re-arms it and the following RC read should return (root cause = a domain V3D/runtime-PM perturbed);
- all three **identical and ON** in both lines ⇒ the RC registers are **not** power/clock gated (matches
  the DTB) — the stall is owned by the deferred execution *context*, and the fix is the **split** (run the
  RC + xHCI hardware bring-up in the earlier single-threaded context, defer only enumeration).

**P43 verdict (metal):** the census was **identical early-vs-deferred** — firmware power/clock exonerated,
exactly as the DTB predicted. The stall is owned by the **deferred execution context**, not power/clock.
That is the split signal → **PIUSB-33** below. (No `boot.rs` reorder ahead of `init_framebuffer` was
needed: P38's working bring-up already ran at the *end* of `build_boot_info` with V3D up — so the P38
context is "pre-SMP / pre-heap / pre-panel / single-threaded," not "pre-V3D." The current `piusb::bringup`
call site already sits there.)

Gates: `./arroyo check` both arches; `UNAOS_V3D=1 UNAOS_GENET=1 UNAOS_PIUSB=1 ./arroyo kernel8-test`
(clean boot, census-skip); `./arroyo test-arm` (virt xHCI KB/mouse/storage enumerate).

### PIUSB-33 — the SPLIT: early hardware bring-up + deferred enumeration

**The evidence-owned fix for the deferred-RC-APB stall.** P43 settled the P42 tree at the "identical
census ⇒ deferred *context* owns the stall" branch. So the RC + xHCI **hardware** bring-up is moved back
into the P38-proven early context, and **only** the enumeration/HID/mass-storage walk stays deferred:

- **Early phase — `piusb::bringup` (tail of `build_boot_info`, `boot.rs`).** Now runs the full
  `bringup_inner` (the census, `dump_firmware_state`'s RC reads, M1 RC reset + link train, M2 VL805
  enumeration + fw load, M3 outbound-window map + xHCI init + **root ports powered**) — up to the
  "controller halted-but-decoding + ports-powered honesty line," **excluding** the device walk. This is
  the exact single-threaded pre-SMP / pre-heap / pre-panel context P38 proved (heap-free — the attach
  allocates no rings; V3D is already up here, and P43 exonerated it). Witness:
  `:: piusb33: early hw bring-up done (<ms>ms) ::` (printed only when `dtb_has_pcie`, so QEMU stays
  silent). The cost is measured so the panel-delay impact of the early placement is honest and
  serial-visible.
- **Deferred phase — `piusb::bringup_task(0)` (BSP, after the GUI/input/render tasks spawn).**
  `enumerate` **only**: it self-gates on `XHCI_READY` (set by the early M3), re-confirms the BAR still
  decodes, then does the heap-backed DMA-side walk — rings/DCBAA/interrupter, `RS=1`, port-connect pump,
  `ADDRESS_DEVICE`, HID/storage enumeration. This touches the **xHCI BAR MMIO** (not the stalling RC APB),
  needs the heap, and runs with the panel already live. Witness:
  `:: piusb33: deferred enumerate done (<ms>ms) ::` plus the existing HID/storage attach lines.

The `piusb31` enter/exit bracket around the (now-early) first RC read is **kept** — harmless and its
witness dump is still useful; it simply no longer straddles a stall. The `power_clock_census` call is
kept (relabeled `early/bringup_inner`) as steady-state instrumentation.

**QEMU:** the census-skip path is unchanged — no `pcie@` node ⇒ `bringup_inner` returns before any RC
MMIO (no early witness), and the deferred `enumerate` reports "honesty line not reached" and returns.
Batteries stay green.

Gates: `./arroyo check` both arches ✅; `UNAOS_V3D=1 UNAOS_GENET=1 UNAOS_PIUSB=1 ./arroyo kernel8-test`
✅ (clean boot, census-skip both halves, all PASS); `./arroyo test-arm` ✅ (virt xHCI MISSION SUCCESS —
KB/mouse/storage). Positive metal verification (early bring-up reaches the honesty line, deferred
enumerate arms the keyboard) is the **P44** attended sitting — the boot that returns the keyboard.

## PI-GENET — BCM2711 on-board Gigabit Ethernet (Broadcom GENET v5) + smoltcp bind (Arc PI-GENET)

The Pi's **first network path.** The BCM2711 integrates a Broadcom "GENET" v5 unimac Ethernet
controller (`ethernet@7d580000`, `brcm,bcm2711-genet-v5`) driving an external BCM54213PE RGMII PHY.
`UNAOS_GENET=1` (the `genet` cargo feature, default OFF) arms `arch/aarch64/genet.rs`: it DTB-resolves
the register base, poison-honest classifies the platform, brings up the UMAC + PHY + TDMA/RDMA
descriptor rings per the Linux `bcmgenet` v5 programming model, reads the station MAC, and binds a
`smoltcp::phy::Device` over the rings through the shared `net_phy` seam (the third rider, after
AARCH64-VNET and ORIN-NET-4). It is **code-complete-prior-to-metal** (like ORIN-NET-4): positive
link/DHCP verification is the attended Pi-4 sitting.

### The load-bearing finding — QEMU 11.0.1 raspi4b does NOT model GENET

The M1 empirical question ("does QEMU model GENET?") is settled on the bench, not assumed. QEMU
`raspi4b` (bcm2838 SoC) does **not** model the GENET block, and — unlike an x86 open-bus read — an
access to the unmodeled register window at ARM-physical `0xFD58_0000` raises a **synchronous external
Data Abort** (`ESR=0x96000010`, EC=0x25, DFSC=0x10, `FAR=0xfd580000`), NOT a poison read. QEMU also
hands `-kernel` boots **no usable DTB** (x0=`0x100`, size 0), so there is no `ethernet@7d580000` node
to resolve either.

Because an unmodeled read *faults* (it does not return `0xffffffff`), the classification is **DTB-gated
before any MMIO**, the exact discipline **PI-USB** uses (piusb's `dtb_has_pcie` guard — QEMU raspi4b
models no PCIe RC either, and touching `RC_BASE` blind would fault). M1 resolves the GENET node from
the live firmware DTB and touches the register window **only** if the DTB actually describes one; a
poison-honest `SYS_REV_CTRL` read then guards against a link-down/absent decode on real metal (the
standing "read before the first write" law — the PI-V3D-1 / FAULT-AT-M1 lesson). On QEMU (no DTB node)
the driver records an honest compiled-present line and returns **before any MMIO** — it never
dereferences an unmodeled window. First metal run of the fault-forward path (the original
documented-fallback probe *did* fault the BSP at `0xFD58_0000`; the DTB-gate fixed it in-arc).

### MAC source

The station MAC comes from the DTB `local-mac-address` property of the GENET node (the RPi firmware
fills it) when present; otherwise the driver falls back to reading the UMAC `MAC0`/`MAC1` registers
(the firmware programs them at boot). The boot log states which source it used.

### Register / datapath model (Linux `bcmgenet` v5)

Sub-blocks in the 64 KiB window: SYS (`0x0000`), EXT (`0x0080`), RBUF (`0x0300`), UMAC (`0x0800`),
RDMA descriptors (`0x2000`) + ring/global regs (`0x2C00`), TDMA descriptors (`0x4000`) + ring/global
regs (`0x4C00`). The driver uses the default descriptor ring index 16 (`DESC_INDEX`) for both RX and
TX, exactly as `bcmgenet_init_dma`. The datapath is a **producer/consumer-index** ring (not the RTL8168
per-descriptor OWN handoff): the driver advances the TX producer index after posting and the RX
consumer index after draining; hardware advances the mirror index. Bring-up order follows
`bcmgenet_open` / `init_umac` / `init_dma`: SYS port mode → UMAC soft reset + RBUF/TBUF flush → MAC +
max-frame-len → MIB reset → RBUF 64B/align → RGMII OOB (mode-enable only) → RX/TX rings → `UMAC_CMD`
TX/RX enable + promiscuous bring-up filter. Interrupts masked (polled). Every register write is
announced on serial before issue. The GENET register window lands in the `0xC000_0000..0xFFFF_FFFF`
Device GiB `boot::build_l1` already maps, so — unlike piusb's outbound window / NET-4's iATU — no new
page-table write is needed once resolved.

### Autoneg-honest link (PI-GENET-2) — speed/duplex/link taken FROM the PHY, never forced

The M2 bring-up **does not** hand-assert `SPEED_1000` in `UMAC_CMD` or `RGMII_LINK` in
`EXT_RGMII_OOB_CTRL`. Instead, after `find_phy`, `phy_resolve` reads the external BCM54213PE's
negotiated result over MDIO — all IEEE 802.3 Clause-22 standard registers: `BMSR` (link + autoneg-
complete), then the highest-common-denominator technology from our advertisement (`ANAR` 0x04 /
1000BASE-T control 0x09) intersected with the link partner's ability (`ANLPAR` 0x05 / 1000BASE-T
status 0x0a). `mac_set_from_link` then programs the `UMAC_CMD` speed bits + `CMD_HD_EN` from that
resolution and sets `RGMII_LINK` **only** when the PHY reports link (the Linux `bcmgenet_mii_setup`
discipline). Rationale: forcing `SPEED_1000` while the PHY negotiated 100M mis-clocks the RGMII pins,
so every TX frame is garbage on the wire — the MAC transmits but no peer parses a valid frame (the
observed "no DHCP OFFER, solid-yellow transport LED, steady beat on the Mac end" signature). Until the
PHY resolves, `UMAC_CMD` speed is left at the 10M floor rather than a fast lie.

### TX evidence (storm / LED-red-herring classes)

After the DHCP + ping exchange, `tx_evidence` logs the software frames-enqueued count against the
hardware TDMA producer/consumer indices (`RING_TDMA_PROD_INDEX` / `RING_TDMA_CONS_INDEX`, hardware-
advanced as it drains descriptors). `cons == prod` with a small count means the ring fully drained
with no runaway re-post — a steady activity LED under those readings is a benign gigabit-link
indication, not a TX storm. The driver's `transmit` bumps the producer index exactly once per frame
(no retransmit loop); DHCP retransmits originate in smoltcp and are bounded by the 5 s lease timeout.

### The ring-wrap fix (PI-GENET-3) — START/END_ADDR are in WORDS, not bytes

Boot-P3's TX evidence caught the concrete defect: `HW TDMA prod_index=201 cons_index=32` — the consumer
frozen at **exactly** the ring depth (32). The MAC drained one full ring pass and never wrapped;
everything after frame 32 sat unconsumed (the solid transport LED; DISCOVER retries past the first ~32
frames never reached the wire). Root cause: the per-ring `DMA_START_ADDR` / `DMA_END_ADDR` registers
count in **32-bit words** (Linux `end_ptr * words_per_bd - 1`, `words_per_bd = 3` for the 40-bit v5
descriptor), but `init_tx` / `init_rx` programmed `END_ADDR = RING_DEPTH × DMA_DESC_SIZE − 1` using the
**byte** stride (12/desc) instead of the word stride (3/desc). That sized the hardware ring region 4×
too large, so the engine's read/write pointer never wrapped at the last valid descriptor — it walked
off into the uninitialised tail of the shared 256-descriptor array and stalled on a null descriptor.
The fix programs `END_ADDR = RING_DEPTH × (DMA_DESC_SIZE/4) − 1 = 95`, consistent with the 32-descriptor
`RING_BUF_SIZE`. The spurious per-descriptor `DMA_WRAP` bit (0x1000) was also removed from every
`length_status` write: the GENET ring path wraps via `END_ADDR`, not a status bit (Linux never sets it
in `bcmgenet_xmit_single` / the ring descriptors), and the bench proved hardware ignores it (it was set
on descriptor 31 yet the ring still failed to wrap).

The **RX** ring carried the identical byte/word bug and is an equal-priority co-suspect: valid DISCOVERs
left at the correct speed this boot yet no OFFER was ever popped, because the RDMA write pointer likewise
never wrapped past descriptor 32 — an OFFER arriving after the first pass landed in a slot the driver
(reading `mod RING_DEPTH`) never revisited. The same word-unit `END_ADDR` fix corrects both rings.

New witnesses (behind the `genet` knob, post-DHCP+ping): `rx_evidence` logs the software popped-frame
count + `rx_c_index` against the hardware RDMA producer index (free-running — the authoritative count of
frames HW delivered; GENET exposes no single simple rx-frames MIB register, so the producer index stands
in rather than fabricate a swept-counter offset under the facts-only rule); `flow_evidence` witnesses the
per-ring flow registers (TDMA `FLOW_PERIOD` / RDMA `XON_XOFF_THRESH`) and the `DMA_CTRL`/`RING_CFG`
readbacks once, ruling out XOFF back-pressure as the stall cause. Both TX and RX evidence lines now tag
`[ring WRAPPED past depth]` vs `[STALLED at ring depth — no wrap]` so the fix is visible on the
transcript. Expected boot-P4: `cons_index` follows `prod_index` past 32 (TX wraps), the RDMA producer
advances past 32 (RX wraps + delivers), and the DHCP LEASE lands.

### DMA / identity-map + coherency

Rings + buffers are heap-allocated; the Pi bare-metal MMU maps RAM identity (VA==PA), so the pointer
doubles as the DMA physical address (the x86 e1000 / NET-4 / VNET invariant). Published with `dsb sy`.
The BCM2711 GENET is I/O-coherent toward DRAM; if attended metal ever shows stale descriptors on a live
link, the fix is clean-before-own / invalidate-before-read on the rings + buffers — **not** a weakening
of the index protocol.

### Serial witness

```
:: PI-GENET: BCM GENET v5 GbE bring-up (DTB @<x0> size=<sz>) ::
# QEMU raspi4b (the classification, fault-free):
:: PI-GENET:   no DTB handed off (x0=0x100, size=0x0) — no GENET node to resolve ::
:: PI-GENET:   GENET driver compiled-present; no GENET node in the DTB (QEMU raspi4b models no GENET,
               or a DTB-less boot) — bring-up SKIPPED before any MMIO ... ::
# Real Pi-4 metal (attended, expected chain):
::   DTB GENET node reg child base 0x7d580000 -> ARM-physical 0xfd580000 (SoC ranges +0x80000000) ::
::   SYS_REV_CTRL = 0x.......6 — LIVE GENET v5 ...; this build MODELS the block ::
::   station MAC = <mac> (source: dtb local-mac-address | umac-reg readback) ::
::   M2 bring-up ... rings up: RX/TX ring 16 (32 desc each); UMAC_CMD readback ... (live) ::
::   PHY autoneg resolved (MDIO addr 1): link UP · aneg COMPLETE · speed 1000M · full-duplex ::
::   >>> REG WRITE (M2): UMAC_CMD speed<-1000M full-duplex (from PHY autoneg) ::
::   >>> REG WRITE (M2): EXT_RGMII_OOB_CTRL RGMII_LINK SET (honoring PHY link) ::
:: PI-GENET ping <gw> (4/4 sent, N/4 replies) [dhcp] link UP => PASS ::
::   TX evidence [post-DHCP+ping]: sw frames-enqueued=N (tx_prod=N) | HW TDMA prod_index=N cons_index=N (drained; no storm) ::
```

If the PHY instead resolves `speed 100M`, the witness makes the previous forced-1000 mismatch visible
directly, and the MAC is programmed for 100M so the DISCOVER goes out valid — the class-1 fix. A
`link DOWN` resolution clears `RGMII_LINK` and the bring-up is an honest bounded no-op.

### Persistent net service + the first TCP service (PI-NET-9, PI-NET-10)

`bind_smoltcp`'s DHCP+ping window is bounded — it returns, and the interface stops being polled, so
nothing could answer the gateway's later ARP who-has / ICMP echo. **PI-NET-9** gives the
DHCP-configured `Interface` + `Device` a home beyond that window (the static `NET_SERVICE`) and a
scheduled kernel task (`net9`, hosted on a secondary core) that polls it every ~4 ms; smoltcp's
`iface.poll` answers ARP + ICMP echo by itself. The `[net9]` witness is rate-limited/change-only.

**PI-NET-10** grows the persistent `SocketSet` to hold one passive TCP socket (static leaked ring
buffers, `2048` RX / `4096` TX) listening on **:80**, and takes one bounded HTTP service step per poll
(`NetService::http_step`): re-arm `listen(:80)` from any non-open state (so the service survives
repeated requests, RST mid-handshake, and half-open closes — a smoltcp socket needs an explicit
re-listen after RST/close), drain the request (path ignored), then once the request is in and TX is
writable, emit a small static **HTTP/1.0 200** page (OS name, hw-pi4 tip sha via `option_env!(
"UNAOS_GIT_SHA")` else the branch label, uptime ms/ticks, the `[net9]` ARP/ICMP reply counters, the
served count, the configured IPv4) and `close`. Point a browser on the bench LAN at
`http://192.168.2.3/` (the Mac-bootpd lease) to see UnaOS answer. Witnesses:
`:: PI-GENET: [net10] http listening :80 ::` once at arm; `:: PI-GENET: [net10] served N requests ::`
rate-limited/change-only. In QEMU (no GENET) the whole service no-ops under the existing DTB-gated
SKIP — `genet_bringup` returns before `bind_smoltcp`/`arm_net_service` ever run.

### Gates green

`./arroyo check` both arches, knob on **and** off; knob-off `./arroyo kernel8-test` = 0 FAIL with
functional byte-identity to baseline (text/data/bss sizes identical; symbol tables identical after
stripping build-path-dependent `.llvm.<hash>` suffixes — the PI-USB-2 build-path-metadata precedent);
knob-on `UNAOS_GENET=1 ./arroyo kernel8-test` = 0 FAIL with the honest DTB-gated skip (BSP survives to
the shell, CAPSTONE 6/6, no exception); `./arroyo test-arm 22`, `UNAOS_GICV3=1 ./arroyo test-arm 40`,
`./arroyo test 22` all unregressed. Positive verification (live link autoneg → MAC → DHCP lease on the
bench LAN → ping) is the attended Pi sitting — see `scripts/pi-genet-bench.md`.
## INSTALL-PI — the installer engine's first LIVE install, on the Pi 4 emmc2 microSD (Arc INSTALL-PI)

`UNAOS_PIINSTALL_CONFIRM=1` (feature `piinstall_confirm` ⇒ `piinstall_arm` ⇒ `piinstall` ⇒ `baremetal`),
default OFF. Glue: `crates/kernel/src/install/pi.rs` (`EmmcInstallTarget` + the three-gate flow), called from
the Pi BSP boot path (`main.rs`, immediately after `emmc2::probe`). This is rung 4's Pi target from the
installer line — and the installer engine's **first full end-to-end execution that needs no bench**.

### Why the Pi is the first LIVE install

QEMU's `raspi4b` **models the BCM2711 SD controller and attaches a real emulated card image** (the in-tree
`drivers::emmc2` SDHCI driver — the same one M6g census + U9/U10 write — drives it, and QEMU exercises the
LEGACY-Arasan leg where the `if=sd` card sits). So unlike ORIN-INSTALL-1 (metal-only — QEMU models no
Tegra234 SDMMC), the whole engine flow (GPT → FAT32 → payload → sha extent-verify) actually runs and PASSes
under CI-grade QEMU against a real (emulated) card.

### `EmmcInstallTarget`

An `InstallTarget` (the arch-neutral engine's seam) over `drivers::emmc2`: `read_sectors` / `write_sectors`
loop the proven single-block `read_block_512` / `write_block_512` (CMD17/CMD24) primitives — bounded
multi-sector looping, exactly as the Orin `SdInstallTarget` loops its single-block path. The engine
(`write_gpt` / `format_esp` / `write_payload_file` / `verify_extents`, `blank_region_sectors`) runs verbatim;
no engine change was needed.

### The three-gate escalation (the seated card is sacred)

On metal the Pi's seated card holds the running system, so the destructive install stands behind three gates
mirroring `sdmmc / sdmmc_arm / install_target`, plus an ABOUT-TO-DESTROY announcement:

- **Gate 1 `piinstall`** — census the card (read-only) + announce identity/capacity/sector-0 class. No write.
- **Gate 2 `piinstall_arm`** — arm the write path: a NON-destructive scratch write/verify/restore ladder on
  the card's LAST block (stashed + restored, every step verified; REFUSED if a GPT is present, whose backup
  header lives in that block).
- **Gate 3 `piinstall_confirm`** — the destructive-confirm gate: the about-to-destroy line, then
  GPT → zero-ESP-metadata → FAT32 → payload → sha extent-verify → `:: INSTALL: pi emmc2 gpt+fat32+copy verify => PASS ::`.

Each feature implies the previous; a plain build compiles NONE of it (module + call site + engine all vanish),
so all machine code + data are unchanged — the only possible delta from baseline is embedded
panic-`Location.line` u32s shifted by the 8-line gated insertion in `kernel_main` (the PI-USB precedent), never
code or behavior.

### QEMU-live witness + host-side verification

`raspi4b` has one SD slot, so the witness run is its OWN QEMU invocation with a **dedicated BLANK scratch
image** in the slot — NEVER the `kernel8-test` battery fixture (which carries HELLO.BIN / the unafs volume the
battery reads back). `./arroyo kernel8-install [secs]` arms all three gates, generates a blank 128 MiB scratch
image, boots against it, and then **re-reads the scratch image ON THE HOST** — protective-MBR (0x55AA + 0xEE),
primary GPT `EFI PART` @LBA1, and the FAT32 boot sector at the ESP's first LBA (`FAT32` fs-type + `UNAOS`
volume label + 0x55AA) — the installer's claim verified from outside the kernel.

Witness of record (2026-07-18, `raspi4b`, blank 128 MiB scratch):

```
:: INSTALL: Gate 1 census — target = Pi emmc2 microSD (262144 x 512B sectors), capacity 262144 blocks (128 MiB), sector-0 = unknown (no recognised signature) ::
:: INSTALL: Gate 2 scratch ladder — write/verify/restore/verify at LBA 262143 => PASS ::
:: INSTALL: ABOUT TO DESTROY: microSD sector-0 = unknown … — the entire card is about to be repartitioned ::
:: INSTALL:   GPT written + parse-back verified — ESP LBA 2048..133119, data LBA 133120..262110 of 262144 sectors ::
:: INSTALL:   ESP formatted FAT32 — fat_sz=1016sec clusters=129008 data@vol+2064 ::
:: INSTALL:   copied UNAOS.IMG (4096 bytes, 8 extents) ::
:: INSTALL:   extent sha-verify (re-read every written extent off the card) => PASS ::
:: INSTALL: pi emmc2 gpt+fat32+copy verify => PASS ::
── host-side ──  PASS protective MBR / EFI PART @LBA1 / FAT32 fs-type / UNAOS label / 0x55AA  → HOST-VERIFY: PASS
```

### Payload adjudication (M2) + metal follow-up

A Pi "install" payload is ultimately the boot volume's FAT files (kernel8.img / start4.elf / config.txt — what
the GPU ROM loads). At the pre-shell BSP call site those are not reachable as a readable clone source, so v1
writes a generated `UNAOS.IMG` marker (honest-and-sufficient for the QEMU witness) and the **self-clone of the
boot FAT files is the named metal follow-up** (the Pi analogue of INSTALL-2). On real hardware the seated card
IS the running system's card: the three gates + about-to-destroy line are exactly that guard, and a metal
install leg wants a dedicated erasable card, never the boot card.

### Gates green

`./arroyo check` both arches; the `piinstall` / `piinstall_arm` / `piinstall_confirm` knob matrix all compile;
knob-off `./arroyo kernel8-test 35` = 0 FAIL (CAPSTONE 6/6 — functionally byte-identical, module compiled
out); the `./arroyo kernel8-install` live witness = in-kernel PASS + host-side `HOST-VERIFY: PASS`;
`./arroyo test-arm 22`, `UNAOS_GICV3=1 ./arroyo test-arm 40`, `./arroyo test 22`, and the `UNAOS_INSTALLDEMO`
engine witness all unregressed. Landing: `review/unaos-install-pi-LANDING.md`.

## ORIN-USB-FIX + NET-4c — sitting-2 verdict fixes (R22)

### ORIN-USB-FIX — why the boot stick never became a block device (and the fix)

**The evidence overturned the Code-11 suspicion.** The R22 sitting-2 capture
(`~/unaos-bench/capture/orin-r22s2/`) shows the JB9i eviction completing cleanly: DISABLE_SLOT 1..8
returns code 1 for the four UEFI-owned slots and code 11 (Slot Not Enabled) for the four that were
never enabled — both the expected outcomes of a blind sweep. Port 1 then enumerates normally and is a
**SuperSpeed hub** (0bda:0489); the boot stick sits BEHIND it. The stick was stranded downstream:
`reset_downstream_port` decoded the SS hub's wPortStatus with USB2 rules, where **bit 9 means
PORT_POWER on a USB3 hub, not Low Speed** (status `0x100203` → "xHCI speed 2"). The slot context then
carried speed 2 / MPS0 8 for an SS device and `ADDRESS_DEVICE` failed with code 4 three times —
`downstream slot disposed (unenumerated)`, no block device, honest install SKIP.

**Fixes (drivers/xhci/mod.rs + arch/aarch64/xusb_tegra.rs):**

- **Boot-walk SS forcing** — `bring_up_hub`'s downstream walk now forces xHCI speed 4 behind an SS
  hub, exactly as the hot-plug path (`service_hub_changes`) already did; the two paths agree.
- **SS MPS0** — `address_downstream` programs EP0 MPS0 = **512** for speed ≥ 4 (USB3 9.6.6), mirroring
  the root path; previously every non-LS downstream device got 64.
- **Eviction completions claimed by address** — JB9i records each DISABLE_SLOT TRB's physical address
  in `evict_pending`; the event dispatch consumes those completions quietly (code 1 = reclaimed,
  code 11 = was not enabled). They no longer print `>>> COMMAND FAILED <<<` nor fall into the
  untracked-completion branch, which had been re-queueing DISABLE_SLOTs for already-evicted slots.
  Claims that outlive the drain window are retired (the command ring wraps). Non-tegra paths never
  populate the array — inert.

The install refusal itself is correct behavior and unchanged. **Metal-owed:** the stick actually
enumerating behind the 0bda hub on Orin silicon, then the INSTALL-2 self-clone. (Separate observation,
not addressed here: port 7's FS device 13d3:3549 loops at dev-desc watchdog ×3.)

### NET-4c — TX-proof instrumentation for the DHCP no-lease (rtl8168_tegra.rs)

NET-4b passed on metal but the 5 s DISCOVER got no lease from a live server, and nothing proved a frame
ever left the NIC. NET-4c adds bounded, read-only evidence:

- **First-TX one-shot proof** in `transmit`: when the first frame of the boot (the DISCOVER on the
  armed path) has its descriptor handed back, print OWN-cleared + the latched ISR (TOK/TER).
- **`net4c_evidence` snapshot** after the discover window (lease or not): TX consumed vs stalled
  counts, last descriptor's OWN bit, latched ISR (ROK/RER/TOK/TER — nothing clears ISR after
  bring-up), RX frames popped and ring slots filled-unread. Reads only.
- **Knob-tunable window**: `UNAOS_NET4_DHCP_MS=<millis>` at build time; unset default stays 5000.

**Metal-owed:** the instrumented no-lease boot — TOK=0 indicts the TX path/descriptor DMA, TOK=1 with
an empty RX ring moves the question to the wire/server side.

### Gates (2026-07-18)

`./arroyo check` and `UNAOS_NET4=1 UNAOS_SDMMC=1 UNAOS_TEGRA=1 UNAOS_GICV3=1 ./arroyo check` — both
arches green. `./arroyo test-arm 30` 0 FAIL; `UNAOS_GICV3=1 ./arroyo test-arm 30` CAPSTONE COMPLETE,
0 FAIL; `./arroyo test 22` (shared xHCI touched) MISSION SUCCESS, 0 FAIL. **Divergence recorded:** the
brief's `UNAOS_TEGRA=1 … test-arm` combination wedges at the UEFI→kernel handoff on QEMU virt at every
commit tested back to pre-SDMMC-3 (pre-existing; tegra builds are metal-only and historically gate
`check`, never `test-arm`).

### NET-4d → 4g — the RX no-lease investigation (rtl8168_tegra.rs)

The instrumented boots turned the DHCP no-lease into a precise, still-open RX riddle. Each step is
bounded, read-only, and keeps every prior witness:

- **NET-4d** — RX-window frame classification (`net4d_classify` / `net4d_window_close`): a full L2/L3/L4
  line for the first frames and always for any BOOTP/DHCP, per-category tally at window close, plus a
  driver-visible OFFER accept-check (xid vs. the captured DISCOVER, dst-MAC). Metal: the DHCP **OFFER
  arrives** (len 346, perfect bytes) — the wire/server side is exonerated.
- **NET-4e** — a `dsb ld` DMA read barrier between the OWN-clear check and the buffer copy (the
  observation-ordering theory). Refuted on metal: barrier live, later frames still all-zero payload.
- **NET-4f** — non-coherent-DMA cache maintenance: `dc ivac` invalidate-before-read on RX (at alloc, at
  recycle, and `[buf,buf+len)` after OWN-clear) + `dc cvac` clean on TX. Refuted on metal: with the
  invalidate live on every read the signature is **identical** — `rx[0]` real, `rx[1..]` carry a real
  DESCRIPTOR length (346/531/551/64…) but an ALL-ZERO payload; popped counts reach the full 32-slot ring.
- **NET-4g** — the riddle-breaker dump (`net4g_desc_dump`, at window close). Code-reading refutes an
  in-driver defect: `alloc_rx` programs each slot with a distinct `rx_buffers + i*RX_BUF_SIZE`,
  `rx_frame_raw` reads the matching buffer, the arena is one contiguous DRAM region (Orin DRAM base
  `0x8000_0000`, so every buffer is equally NIC-reachable — no partial inbound window), and the ring is
  provably coherent (the CPU observes the NIC's per-slot length write-backs, so the buffers are coherent
  too). That leaves exactly one metal-only unknown: does `desc[i].addr` hold what the driver programmed?
  The C+ RX engine PRESERVES `addr` across completion, so the dump prints raw `opts1/opts2/addr` next to
  the programmed address for the first `NET4G_DUMP_N` (8) slots with a MATCH / ADDR-MISMATCH verdict.

**Metal-owed (decisive):** one instrumented `[net4g]` boot. An **ADDR-MISMATCH** localizes the defect to
the descriptor semantics (format/stride — an in-file fix). **All-MATCH** proves the descriptors are
correct and the payload-to-nowhere is a DMA-write reachability question (SMMU / inbound iATU) **below the
NET-4 driver's lane** — a STOP-and-report boundary for a follow-up arc.

### NET-4h → 4n — the inbound-DMA path, and the RX defect root-caused to 64-bit DMA left OFF (rtl8168_tegra.rs)

The `[net4g]` boot returned **all-MATCH**, so the RX riddle became a DMA-write reachability question. The
inbound path was built and armed, layer by layer, and finally root-caused **back inside the driver**:

- **NET-4h** — the missing INBOUND iATU (`program_inbound_atu`). The M1-fix programmed only the OUTBOUND
  region (CPU → NIC registers); an incoming bus-master write TLP needs an INBOUND region to reach DRAM.
  Armed one identity region 0 covering all of RAM (`dram_window(ram_gib_mask)` → `[0x8000_0000,
  0x2_8000_0000)`), BASE = TARGET = DRAM base. Metal: armed, readback confirmed — **the zeros survived.**
- **NET-4i** — the SMMU stream below the iATU (`smmu_tegra::net4i_*`). Recon of PCIe-C0's stream (sid 0x9)
  found **CLIENTPD=1 / USFCFG=0** on both MMU-500 instances — the SMMU is globally bypassing, the stream is
  already untranslated. Nothing to arm; **the zeros survived** this too.
- **ORIN-DMA-WINDOW** — the heap-guard now DERIVES the inbound window from the RC's `dma-ranges` and
  constrains the heap into it (see §ORIN-RAS-2 → ORIN-DMA-WINDOW). This also moved the heap **high**
  (~9.6 GiB) for good, exposing the defect the low-heap boots had masked.
- **NET-4m** — the speculation-fenced buffer-DRAM probe (`[net4m]`, `UNAOS_NET4_RINGDUMP`). Boot-16 verdict:
  `rx[1..4]` read the raw buffer DRAM **ZERO** with a real descriptor length → **writes-to-nowhere**, not a
  cache artifact. The RC corroborated it: an **IOB `FillWrite` RAS, ADDR `0x8000000000000200`** (stripped
  `0x200` = the fabric slave-error sink for an inbound write matching no inbound region).

> **[SUPERSEDED by NET-4q]** — the NET-4n → NET-4n2 → NET-4o → NET-4p arc below rests on the premise that
> `CplusCmd.PCIDAC` is the "64-bit buffer-DMA enable" and that its failing to latch proves a 32-bit-only
> payload path. Per the L4T facts that premise is wrong: PCIDAC is a dead parallel-PCI relic, and the PCIe
> 8168 forms 64-bit (DAC) TLPs natively from the descriptor's `__le64 addr`. NET-4q emits the full 64-bit
> address (High-before-Low ring bases) and removes the sub-4 GiB arena and the inbound-iATU alias. The
> narrative below is retained as the investigation record; see **NET-4q** at the end of this section.

- **NET-4n — the fix.** With the inbound iATU armed identity over the true buffer PAs and the SMMU
  bypassing, the addresses *reaching* them were wrong. Root cause **in this driver**: the C+ engine was
  left in **32-bit payload-DMA mode** — `CPlusCmd.PCIDAC` (bit 4) clear (boot-16 read back `0x2021`). The
  engine reaches the descriptor **ring** through the dedicated 64-bit `RDSAR`/`TNPDS` registers (so a
  >4 GiB ring fetches + writes back fine — the ring stays coherent, the NET-4m asymmetry), but for the
  per-buffer **payload** write it uses only `Desc.addr[31:0]`. With the heap seated high (buffers at
  `0x2683cbXXX`, net4g `[MATCH]`) the payload address truncates to ~1.6 GiB, **below** the inbound iATU's
  `0x8000_0000` base → no region matches → the `0x200` FillWrite RAS + a buffer that keeps its
  `alloc_zeroed` zeros. Only the FIRST buffer filled after `RxEnb` lands cleanly (address latched from the
  ring context); `rx[5]`'s "nonzero" is a torn hi/lo write, the same defect. **Fix:** set `CPlusCmd.PCIDAC`
  in `init_rings` so every payload TLP carries the full 64-bit `Desc.addr` (the r8169 `NETIF_F_HIGHDMA`
  path). This is the **preferred "silicon-is-64-bit-capable" fork** — the >4 GiB `RDSAR` fetch proves the
  capability; the sub-4 GiB DMA-arena fork stays as the fallback if a metal boot shows truncation survive.

**Expected boot-17 (metal-owed):** `rings up: … CPlusCmd 0x2031 PCIDAC=1 (64-bit DMA ENABLED)`, **no**
`0x200` IOB `FillWrite` RAS, `[net4m]` all-**nonzero** across the ring, and the DHCP **ACK** lands → a
`[dhcp]` lease instead of the `[static]` fallback. QEMU cannot exercise the tegra path; the gates prove
non-regression only.

- **NET-4n2 — PCIDAC is written but does not LATCH; re-apply it as the FINAL `CPlusCmd` write.** Boot-17
  showed the RMW **issue then revert**: `>>> REG WRITE (NET-4n): CPlusCmd[0xe0] 0x2021 -> 0x2031` at the
  top of `init_rings`, but the rings-up readback came back `CPlusCmd 0x2021 PCIDAC=0 (64-bit DMA NOT
  latched)` — bit 4 dropped during the ring/`RxEnb`/`RCR` programming, and the DHCP still no-leased with the
  same `0x200` FillWrite RAS. **Which cause:** the two candidates were (1) a later `CPlusCmd` write clobbers
  it, or (2) the write needs a config-unlock/ordering window. A **static trace rules out (1)**: the pre-ring
  RMW is the **only** write to `CPlusCmd` (`0xE0`) in the driver, it already sits inside the `CFG9346`
  unlock window, and **no** register programmed after it aliases `0xE0/0xE1` (`RDSAR`@`0xE4`, `RMS`@`0xDA`,
  `MTPS`@`0xEC`, `TCR`@`0x40`, `RCR`@`0x44`, `CR`@`0x37` all miss it). So the revert is **silicon**: this
  RTL8168 does not hold the DAC bit when it is set **before** the descriptor engine is armed (the r8169
  order writes `C+CR` late). **Fix:** re-apply `PCIDAC` as the **final `CPlusCmd` write** — after `RCR`,
  still inside the `9346` unlock window, as an RMW with a bounded 3-attempt confirm loop and an **immediate
  readback** printed after the store; the `9346` lock moves to after it so the store lands unlocked. The
  pre-ring set is kept (its delta vs. the final re-read is the revert oracle), and the rings-up `PCIDAC=N`
  line remains the second, independent confirmation.

  **Expected boot-18 (metal-owed):** `>>> REG WRITE (NET-4n2): CPlusCmd[0xe0] 0x2021 -> 0x2031 (re-apply
  PCIDAC — final C+CR write, post-RCR; attempt 0)` immediately followed by `CPlusCmd readback after final
  write = 0x2031 PCIDAC=1 (LATCHED)`, then `rings up: … CPlusCmd 0x2031 PCIDAC=1 (64-bit DMA ENABLED)`,
  **no** `0x200` IOB `FillWrite` RAS, `[net4m]` all-**nonzero**, and the DHCP **ACK** → a `[dhcp]` lease.
  The decisive negative branch: if the readback stays `0x2031`→`0x2021` after the final write under unlock,
  the loud `!! NET-4n2: PCIDAC WILL NOT LATCH …` line proves the C+ 64-bit-DAC path unusable on this
  silicon and hands off to a placement/reachability fork — first attempted as the **sub-4 GiB DMA-arena**
  (NET-4o, below), which boot-19 proved impossible on this board, then resolved by the **inbound-iATU alias**
  (NET-4p, below). QEMU cannot exercise the tegra path; the gates prove non-regression only.

- **NET-4o — PCIDAC won't latch (boot-18 settled it): give the NIC a sub-4 GiB DMA arena. `[REVERTED —
  boot-19]`** Boot-18 fired
  the decisive negative: `!! NET-4n2: PCIDAC WILL NOT LATCH … C+ 64-bit-DAC path unusable on this silicon`,
  `[net4m] rx[1..5] nonzero=false`, `NET: no lease`. The C+ engine's `PCIDAC` bit does not hold on this
  RTL8168 variant even as the final `CPlusCmd` write under `9346` unlock, so the **per-buffer payload DMA is
  32-bit only** (`Desc.addr[31:0]`) — while `ORIN-DMA-WINDOW` seats the heap **high** (~9.6 GiB), so a heap
  buffer PA truncates below the inbound iATU base `0x8000_0000` → the `0x200` `FillWrite` slave-error + zero
  payloads. Placement below 4 GiB is the last lever, and it is what NET-4o pulls.

  **The arena.** The valid window is **`[0x8000_0000, 0x1_0000_0000)`** — simultaneously `< 4 GiB` (a 32-bit
  payload address reaches it) and `>= 0x8000_0000` (inside the NET-4h inbound iATU identity window). A tiny
  (256 KiB) carveout-clean span there holds the **entire** NIC DMA surface: RX descriptor ring, 32×2 KiB RX
  buffers, TX descriptor ring, 8×2 KiB TX buffers (≈88 KiB used). The kernel heap stays HIGH (ORIN-DMA-
  WINDOW); this is a **separate small arena**, not a heap move.

  **Where it's seated (the lane call — self-contained tegra/net lane, NO shared-allocator change).**
  `mmu_tegra::select_heap_region` (a `tegra`-gated jetson-lane file) already scans the UEFI-reserved + DTB
  `/reserved-memory` carveouts and derives the PCIe inbound-DMA window(s) from `dma-ranges`. NET-4o extends
  that **same** scan: in the derived-window success path it also seats the **LOWEST** carveout-clean 256 KiB
  span inside `[0x8000_0000, 0x1_0000_0000)` ∩ a derived window, **excluding the (high) heap span** so the
  two never collide by construction, and publishes `(base, size)` via `net4_dma_arena()`. The RTL8168 driver
  reads that and bump-allocates rings + buffers from it through its **own** `DmaArena` (a base+cursor bump
  pointer in `rtl8168_tegra.rs`) — the shared global allocator is **untouched**. Identity-mapped Normal-WB
  RAM ⇒ `base` doubles as the PA, and the existing NET-4f cache maintenance (per-pop `dc ivac`) still
  applies unchanged. If no clean low span exists, `mmu_tegra` witnesses `NET-4o — WARN … UNSEATED` and the
  driver **fails closed** (`!! NET-4o: no sub-4GiB DMA arena seated … REFUSING ring alloc`) rather than
  re-arm the truncation. The `PCIDAC`/`[net4m]`/RINGDUMP instrumentation is kept; `PCIDAC=0` at rings-up is
  now the **expected, correct** reading (32-bit payload DMA into the sub-4 GiB arena is sufficient).

  **Expected boot-19 (metal-owed):** at heap-guard, `:: tegra: NET-4o — NIC DMA arena [0x8…, …) (256 KiB)
  seated sub-4GiB …`; at ring bring-up, `:: PCIE4: NET-4o — NIC DMA arena [0x8…,0x8…) (256 KiB) sub-4GiB,
  inside iATU window ::` with the ring/buffer PAs now in `[0x8000_0000, 0x1_0000_0000)`; **no** `0x200` IOB
  `FillWrite` RAS; `[net4m]` **all nonzero** (the ACK lands in a reachable buffer); and the DHCP **lease**
  (`NET: DHCP lease …` / `[dhcp]`). QEMU cannot exercise the tegra path; the gates prove non-regression only
  (default `check` + `UNAOS_NET4=1 UNAOS_TEGRA=1` `check`, default `test-arm`, and the `UNAOS_VNET` seam
  regression — vnet lease + the NET-4j reproducer stay PASS).

- **NET-4p — no clean low DRAM exists: keep the buffers HIGH and ALIAS the truncation (the correct IOMMU
  use).** Boot-19 refuted NET-4o's premise: `!! NET-4o: no sub-4GiB DMA arena seated (mmu_tegra HEAP-GUARD
  found no clean low span) — REFUSING`. The window `[0x8000_0000, 0x1_0000_0000)` = `[2 GiB, 4 GiB)` is
  packed with Tegra firmware carveouts (OPTEE `CO:43 @0xbe000000`, BPMP/TSEC/…) + UEFI reservations — there
  is **no** carveout-clean 256 KiB span, so the arena can never seat and the NIC never comes up. The sub-4 GiB
  arena fork is **dead** on this board. NET-4o is **REVERTED** — both `mmu_tegra::select_heap_region`'s arena
  selection (`net4_dma_arena`, `NET4O_ARENA_*`, `lowest_clean_in`) and the driver's `DmaArena`; rings +
  buffers return to the **high kernel heap** (pre-NET-4o `alloc::alloc::alloc_zeroed`), so there is no
  fail-closed low-arena path and the NIC boots.

  **The alias.** The inbound iATU translates PCIe bus addresses → CPU/fabric addresses. The C+ engine's
  per-buffer payload write is permanently 32-bit (`Desc.addr[31:0]`; PCIDAC won't latch), so a high-heap
  buffer PA `0x2683cbXXX` truncates to `0x683cbXXX` — **below** the `0x8000_0000` identity base → no inbound
  region matches → the `0x200` `FillWrite` slave-error + a zeroed buffer. NET-4p adds, per DMA buffer span,
  a dedicated **inbound-iATU ALIAS region** that maps the **low-32-bit alias** of the span back to the real
  high PA: `BASE = buf_pa & 0xFFFF_FFFF`, `LIMIT = BASE + span − 1`, `TARGET = buf_pa`. The NIC's truncated
  write to `BASE + off` now MATCHES and translates to `buf_pa + off` = the real high buffer — **no
  truncation loss, buffers stay in the high heap, no clean low DRAM needed.** Only the **RX and TX buffer
  spans** are aliased: the descriptor **ring** is fetched/written back through the dedicated 64-bit
  `RDSAR`/`TNPDS` path (metal-proven un-truncated — the ring stayed coherent while the payloads vanished), so
  it needs no alias. RX and TX buffers are separate heap allocations, so each gets its own region on a spare
  inbound index (**1** = RX, **2** = TX; index **0** = the NET-4h identity region).

  **Where it's done (self-contained tegra/net lane).** `program_inbound_alias` (`rtl8168_tegra.rs`) programs
  the regions from `init_rings`, right after the buffers are allocated and **before** `RxEnb`/`TxEnb`, so the
  first payload write is already covered. `mmu_tegra` is only *reverted* here — no new mmu logic; the shared
  allocator is untouched.

  **Collision check (critical, fail-closed — `arm_one_alias`).** Before arming, each alias window is checked
  and the whole ring bring-up **refuses** on any collision: (a) a span already sub-4 GiB inside the identity
  region needs no alias (truncation is a no-op) — skipped; (b) a truncated span crossing the 4 GiB boundary
  can't be one contiguous region — refused; (c) overlap with the NET-4h **identity inbound region** — refused
  (so a successfully-armed alias is always **< the DRAM base**); (d) overlap with controller-0's **PCIe
  MEM/BAR window** (`ranges`, resolved from the DTB) — refused (peer-to-peer mis-route hazard); plus a check
  that the RX and TX alias windows don't overlap each other. The **MSI doorbell** needs no separate test: a
  firmware-allocated MSI target page lives in DRAM (`≥` the DRAM base), and any armed alias is `<` the DRAM
  base by (c), so an alias can never collide with it — the one sub-DRAM-base inbound hazard is the PCIe
  MEM/BAR window, which **is** checked. On the observed placement (buffer alias `~0x683cbXXX ≈ 1.63 GiB`,
  DRAM base `0x8000_0000 = 2 GiB`, PCIe MEM window at `0x4000_0000`) the alias is clear of both.

  **Expected boot-20 (metal-owed):** at ring bring-up, `[net4p] inbound iATU ALIAS region 1 (rx-buffers) …
  truncated PCIe DMA [0x683c…..] -> real DRAM 0x2683c… (up-translate)` and `region 2 (tx-buffers) …`, each
  followed by `[net4p] alias region N … readback: BASE=… LIMIT=… TARGET=0x2… CTRL2=0x8… (enabled=1)` (the
  **alias witness**); the NET-4n2 `!! PCIDAC WILL NOT LATCH … EXPECTED — NET-4p's inbound-iATU alias makes
  32-bit payload DMA sufficient`; **no** `0x200` IOB `FillWrite` RAS; `[net4m]` **all nonzero** (the ACK
  lands in a reachable buffer); and the DHCP **lease** (`NET: DHCP lease …` / `[dhcp]`). QEMU cannot exercise
  the tegra path; the gates prove non-regression only (default `check` + `UNAOS_NET4=1 UNAOS_TEGRA=1` `check`,
  default `test-arm`, and the `UNAOS_GICV3=1 UNAOS_WITNESS=1 UNAOS_VNET=1 test-arm` seam regression — vnet
  lease + the NET-4j reproducer stay PASS).

- **NET-4q — the 8168 IS 64-bit-DMA capable: emit the full descriptor address, drop the alias.**
  **The 32-bit-payload premise (NET-4n) and everything built on it (the NET-4o sub-4 GiB arena, the NET-4p
  inbound-iATU alias) are SUPERSEDED.** The L4T reference (`r8169_main.c`) settles the capability question:
  the driver requests a **64-bit** DMA mask for every 8168c-and-later (gate: `mac_version >= VER_18`; our
  PCIe 8168 qualifies) and performs 64-bit RX/TX **purely via the descriptor's `__le64 addr` field** — a
  full 64-bit dword inside every descriptor. `CplusCmd.PCIDAC` (bit 4) is a **parallel-PCI "Dual Address
  Cycle" relic** that `r8169` **never sets** for a PCIe 8168/8125 and in fact **masks out** of the value it
  writes (`CPCMD_MASK`); on PCIe a 64-bit (DAC) TLP is formed **natively** from the descriptor high dword,
  not gated by any C+ bit. So the boots-16..18 observation *"PCIDAC won't latch"* is **expected and
  harmless** — a no-op on this silicon — **not** evidence of a 32-bit-only payload path. The
  `PCIDAC-won't-latch ⇒ 32-bit ⇒ arena ⇒ alias` chain was a misdiagnosis of a dead legacy bit.

  **The actual init divergence (the tension boot-16/20 posed).** Our RINGDUMP already showed the RX
  descriptor carrying the full `addr=0x2683cb000` `[MATCH]` (high dword `0x2` present) — the descriptor path
  was **never** truncating in software. The one place our sequence differed from the documented r8169 order
  is the descriptor-**ring** base registers: `RDSAR` (low `0xe4` / high `0xe8`) and `TNPDS` (low `0x20` /
  high `0x24`) were written **Low-then-High**; r8169 writes the **High dword before the Low** as a documented
  erratum ordering (some 8168 variants only latch the base when the low dword lands with the high already in
  place). NET-4q reverses both to **High-before-Low**.

  **The fix (primary, do-it-right).** (a) Program `RDSAR`/`TNPDS` as full 64-bit hi/lo pairs, **High first**;
  (b) **remove the PCIDAC writes** (NET-4n/4n2) entirely — the rings-up readback keeps `PCIDAC` only as a
  witness, **expected clear**; (c) **remove the NET-4p inbound-iATU alias** (`program_inbound_alias`,
  `arm_dma_aliases`/`arm_one_alias`, and the driver's `atu_base`/`ident_*`/`mem_*` fields). The NIC then
  emits `0x2683cb000` in a DAC TLP natively; the **NET-4h region-0 identity** `[0x8000_0000, 0x2_8000_0000)`
  already covers the high buffer PAs (~9.6 GiB), so the payload lands identity-translated — no alias, no
  arena, no PCIDAC. `[net4m]`/RINGDUMP and the readback witnesses are retained.

  **Expected boot-21 (metal-owed):** at ring bring-up, `>>> REG WRITE (M2): RDSAR[0xe4] = 0x2683ca000 (RX
  ring …; hi-before-lo)` + `TNPDS[0x20] = 0x… (…; hi-before-lo)`; the RINGDUMP RX descriptor `addr=0x2683cb…
  [MATCH]` (full 64-bit); `rings up: … CPlusCmd 0x2021 PCIDAC=0 (expected clear; 64-bit DMA rides the
  descriptor addr)`; **no** `0x200` IOB `FillWrite` RAS; `[net4m]` **all nonzero** (the ACK lands in the
  natively-reached high buffer); and the DHCP **lease** (`NET: DHCP lease …` / `[dhcp]`).

  **Fallback (only if a provably-correct full-64 descriptor STILL yields zero on metal).** That would be the
  first real evidence the specific NIC/RC integration cannot emit >4 GiB TLPs. Only then, re-arm the inbound
  alias per the facts: write **`UPPER_BASE` + `UPPER_TARGET`**, keep `base ≡ target (mod 64 KiB)`, use a free
  inbound index, set `CTRL2 = ENABLE` and **read it back**. Do not lead with it — the alias is the wrong
  layer if the primary works.

  QEMU cannot exercise the tegra path; the gates prove non-regression only (default `check` + `UNAOS_NET4=1
  UNAOS_TEGRA=1` `check`, default `test-arm`, and the `UNAOS_GICV3=1 UNAOS_WITNESS=1 UNAOS_VNET=1 test-arm`
  seam regression — vnet lease + the NET-4j reproducer stay PASS).

- **NET-4r — boot-24 fires NET-4q's fallback: native-64 falsified on silicon; re-arm the alias CORRECTLY.**
  Boot-24 ran NET-4q for real. RINGDUMP proved the descriptors carry the **full** 64-bit buffer addresses
  (`addr=0x2683cb… [MATCH]`, high dword `0x2` present, EOR + hi-before-lo ring bases in) — and the result was
  **still no lease** (5000 ms, 83M polls) + the return of the `0x200` sink RAS (IOB `IERR=CBB Interface
  Error ADDR=0x8000000000000200` + ACI `FillWrite Error ADDR=0x…200`). A **provably-correct** full-64
  descriptor yielding the sink is the first real evidence this **RTL8168/Tegra-RC integration cannot
  emit/carry a >4 GiB TLP**: the payload truncates to `addr[31:0]` on the wire, landing below the
  `0x8000_0000` DRAM/identity base → the fabric sink. This is exactly the falsification clause NET-4q named.

  **The fix (the sanctioned fallback, done to the letter of `L4T-FACTS-NET.md` §A0-A5).** Keep NET-4q's
  full-64 descriptor + ring path **unchanged** (correct per the reference driver; the delivery vehicle if the
  NIC ever emits full-64 natively — that TLP hits the NET-4h identity region). Re-arm the DWC **inbound-iATU
  ALIAS** as the delivery mechanism, correctly this time:
  1. **Free index, witnessed.** `enumerate_inbound_windows` reads each inbound region's `CTRL2` enable bit
     (unroll blocks at `atu_base + (index<<9)|BIT8`, §A5) and logs the enabled-index mask; index 0 = the
     NET-4h identity, aliases take clear indices — no index collision (NET-4p's "TX region shadowed").
  2. **Full readback + refuse-to-proceed.** `program_inbound_alias` writes `LOWER/UPPER_BASE` ← truncated
     32-bit bus base, `LIMIT` ← 64 KiB-rounded end, `LOWER/UPPER_TARGET` ← the real high PA, then **reads
     every register back** and REFUSES (fails the whole bring-up closed) on any mismatch — the `UPPER_TARGET`
     `0x2` dword **boot-20 lost** is the whole point.
  3. **Congruence.** `alias_base = target & 0xFFFF_FFFF` ⇒ `alias_base ≡ target (mod 64 KiB)` by
     construction; `alloc_rx`/`alloc_tx` are nudged to **64 KiB alignment** so both are 64 KiB-aligned
     outright and the controller's 64 KiB granularity (§A2) rounds nothing (§A3). Congruence is witnessed.
  4. **`CTRL2 = ENABLE` only** (no increase-region-size — the match window is sub-4 GiB, §A0/§A2), with the
     `ENABLE` bit **polled** on readback (§A5 the driver loops on it).
  5. **Both ring AND buffer blocks covered.** `arm_dma_aliases` aliases the RX ring, RX buffers, TX ring, and
     TX buffers (boot-24 could not prove the ring rides un-truncated on this silicon; a genuinely-full-64 ring
     TLP simply hits the identity region and the truncation-keyed alias never matches — harmless). Collision
     checks (4 GiB-crossing, PCIe MEM/BAR overlap, alias-vs-alias) fail closed. New verbosity is knob-gated
     under `UNAOS_NET4`.

  **Expected boot-25 (metal-owed):** `[net4r] inbound iATU enumeration: enabled-index mask = 0x0001` (only
  the identity region 0); per alias `[net4r] … congruence: alias 0x683c… = target 0x2683c… (mod 64KiB) OK`;
  `[net4r] alias region N (…) readback: BASE=0x683c… LIMIT=0x683c… TARGET=0x2683c… UPPER_TARGET=0x00000002
  CTRL2=0x80000000 enabled=1` for every armed region (all MATCH); `[net4r] N inbound alias region(s) armed +
  readback-proven; RX/TX ring AND buffer blocks all covered`; then **no** `0x200` IOB/ACI RAS; `[net4m]` all
  nonzero; and the DHCP **lease**. A readback MISMATCH (`!! [net4r] … READBACK MISMATCH …`) refuses the
  bring-up cleanly instead of DMAing into a sink — the honest negative.

  QEMU cannot exercise the tegra path; the gates prove non-regression only (default `check` + `UNAOS_TEGRA=1
  UNAOS_NET4=1 UNAOS_VUGRAS=1` `check`, default `test-arm` MISSION SUCCESS, and `UNAOS_GICV3=1
  UNAOS_WITNESS=1 UNAOS_VNET=1 test-arm` — vnet lease + the NET-4j reproducer stay PASS).

- **NET-4s — index 2 does not exist: probe the true window count, consolidate to ONE covering region.**
  Boot-25 ran NET-4r's one-alias-per-block plan for real. `alias region 1 (rx-ring) readback: BASE=0x683d0000
  … UPPER_TARGET=0x00000002 CTRL2=0x80000000 enabled=1 (after 0 polls)` — **index 1 armed and
  readback-PROVED on silicon**. Then `alias region 2 (rx-buffers) readback: BASE=0 … enabled=0 (after 1000
  polls)` → MISMATCH → the NET-4r readback ritual correctly **fail-closed** the bring-up (no DHCP attempted,
  the honest negative doing its job). Verdict: the **Tegra234 DWC RC implements FEWER inbound windows than the
  8 unroll CSR blocks a CTRL2-read enumeration sees** — likely just 2 (index 0 = the NET-4h identity, index 1
  = ours). NET-4p's "TX region shadowed" is thereby explained: those higher indices never existed. Demanding
  one index **per** block (four aliases) could never succeed on this silicon.

  **The fix** keeps NET-4r's full readback ritual + fail-closed **unchanged** and:
  1. **Discovered window count, not assumed.** `probe_inbound_windows` replaces the CTRL2-read enumeration
     with a **writability probe** (`L4T-FACTS-NET.md` §A5 / the `dw_pcie_iatu_detect` idiom): for each index,
     write a probe value (`0x1111_0000` — low-16 = 0, since `LOWER_TARGET[15:0]` is hardwired 0, §A2) to
     `LOWER_TARGET`, read it back, and **restore** the original; an unimplemented window does not retain the
     write. Windows are contiguous from 0, so the first non-sticking write bounds `num_ib_windows`. The live
     ENABLED index 0 (the identity, in use) is counted present without a destructive write. The count and the
     enabled-index mask are witnessed (`[net4s] inbound iATU probe: N implemented window(s) …`).
  2. **One covering region, not four.** `arm_dma_aliases` consolidates every block that needs aliasing (RX
     ring, RX buffers, TX ring, TX buffers — all high-heap, all carrying the same high dword `0x2` in the
     boot-25 `0x2683c…-0x2683f…` neighborhood) into a **single** DWC inbound region at the proven-armable
     index 1. Offset-preservation (§A1: `translated = target + (incoming − base)`) makes one 64 KiB-aligned
     window whose fixed up-translate offset is `high_dword << 32` offset-EXACT for every block: covering base
     = min truncated-low-32 floored to 64 KiB, limit = max block-end rounded up, `target = (high << 32) |
     base`. The blocks all sharing one high dword is **required** (a single region applies one offset) and
     enforced fail-closed; the congruence, 4 GiB-crossing, and PCIe MEM/BAR-overlap guards remain. If the heap
     ever scatters the blocks across a 4 GiB boundary, the covering region refuses rather than mistranslate —
     the remedy is a re-seated arena, not more regions.
  3. **NET-4r's `program_inbound_alias` readback ritual + fail-closed are untouched** — it just runs once, for
     the covering region.

  **Expected boot-26 (metal-owed):** `[net4s] inbound iATU probe: 2 implemented window(s) … enabled-index
  mask = 0x0001`; per-block `[net4s] rx-buffers [0x2683d…] needs alias: truncated bus [0x683d…], high dword
  0x2`; `[net4s] covering window: base 0x683c… limit 0x683f… target 0x2683c… (up-translate +0x200000000) …
  congruent(mod 64KiB)=1 64KiB-aligned=1`; `[net4s] consolidating all N aliased block(s) into ONE covering
  region at inbound index 1 (of 2 implemented)`; the single `program_inbound_alias` readback all-MATCH
  (`UPPER_TARGET=0x00000002 CTRL2=0x80000000 enabled=1`); `[net4s] 1 covering inbound alias region armed +
  readback-proven at index 1; all N DMA block(s) … covered by one window`; then **no** `0x200` IOB/ACI RAS;
  `[net4m]` all nonzero; and the DHCP **lease**. QEMU cannot exercise the tegra path; the gates prove
  non-regression only (default `check` + `UNAOS_TEGRA=1 UNAOS_NET4=1 UNAOS_VUGRAS=1` `check`, default
  `test-arm` MISSION SUCCESS, and `UNAOS_GICV3=1 UNAOS_WITNESS=1 UNAOS_VNET=1 test-arm` — vnet lease + the
  NET-4j reproducer stay PASS).

- **NET-4v→4A — the RX payload sinks to a STUCK buffer; mechanism localized below the driver lane.**
  > **[REFUTED by NET-4F — read that entry first.]** The "stuck at buffer 1 / last descriptor of a 2-deep
  > prefetch burst" signature below is an ARTIFACT of `[net4z]`'s content-matching scan: with the completed
  > slot's buffer unwritten, `out` is all zeros and the scan returns the first UNWRITTEN buffer, which is
  > index 1 once buffer[0] holds the one frame that lands. The same boot contradicts it one line apart
  > (`[net4m] rx[1] … nonzero=false` vs `[net4z] rx[1] … landed-in-buffer-index=1`). The narrative below is
  > retained as the investigation record; the mechanism-(a) *shape* it asserts does not stand.
  With the inbound alias armed and readback-proven (net4v `covers=ALL`), both SMMU instances globally
  bypassed (net4x), and the descriptor rings clean-published to the PoC (net4x), the residual RX defect
  was scaled and localized: only slot-0 recycles ever carried payload while later slots read DRAM-zero at
  real writeback lengths. NET-4y disabled early-RX (RX_EARLY_OFF) and wrote CPlusCmd masked per r8169;
  NET-4z's scan-all destination witness then produced the decisive fact (boot-36-retry): **rx[0]→buffer 0,
  rx[1]→buffer 1, rx[2..7]→buffer 1 STUCK** (the LAST descriptor of a 2-deep prefetch burst), with
  per-slot OWN/len writebacks correct throughout and ring DRAM carrying the correct distinct addresses
  (net4x [MATCH]). **NET-4A verdict (code analysis):** mechanism (a) — **NIC-internal descriptor-address
  REUSE** — survives; the NIC latches the last-fetched descriptor's buffer address and does not re-fetch,
  while its OWN/len writeback rides the correctly-advancing internal ring index. Mechanism (b) —
  per-pop cache-line interplay on the 16 B-strided ring — is **refuted**: (1) no clean/invalidate on the
  ring can substitute one descriptor's `addr` into another slot (every maintenance point re-derives the
  correct addr; a stale whole-line clean at worst resurrects a same-line neighbor's OWN with its OWN
  correct addr); (2) the (b) partially-stale sub-case predicts a zero-addr → bus-0 `0x200` sink, but the
  landing is a VALID buffer with no RAS. The sanctioned (b) fixes don't apply: 64 B descriptor padding is
  illegal (fixed 16 B C+ stride, no programmable descriptor-size register), and a non-cacheable ring is an
  mmu_tegra arc — `map_mmio_window` is 1-GiB-block granular and would turn the heap's RAM GiB into Device
  memory (breaking `ldxr/stxr`). So there is **no in-file functional fix**; the reuse is a NIC/RC
  descriptor-fetch (or inbound descriptor-READ coherency) behavior below the driver's programming lane.
  NET-4A lands the honest refutation (NET-4v precedent) plus a cross-pop `[net4A]` witness: it correlates
  net4z's per-pop landing indices and emits ONE verdict line when ≥4 consecutive pops land in the same
  buffer while the completed slot advances 1:1 — machine-checkable proof of the reuse on the next boot,
  and its refutation if a future change makes landing-index == completed-slot.

- **NET-4F — the ring makes ONE PASS and goes dry; and the NET-4A verdict is an artifact of its own
  witness. `[REFUTES NET-4A; withdraws NET-4C's motivating evidence]`**

  **(1) The structural fact, from the record, not a new boot.** `[net4d window-close] … total popped=N`
  appears **53 times** across the bench capture set, spanning the whole campaign. **N never once exceeds
  `NUM_RX` = 32**, and most windows land exactly on 32
  (`awk 'match($0,/total popped=[0-9]+/)…' ⇒ windows: 53  MAX: 32`). `rx_count` is cumulative for the
  boot, so this is not per-window: **no recorded boot has ever popped a 33rd frame**, and `rx_cur` has
  never wrapped 31 → 0. The RX ring delivers exactly one pass through the descriptors published before
  RxEnb and then stops for good. A driver whose per-descriptor addressing were merely wrong would keep
  completing frames; something ends the ring at the RECYCLE.
  The C+ engine has a documented way to stop exactly like that: fetching a HOST-owned descriptor — which
  happens the instant it catches up with a driver re-arming behind it — raises **ISR.RDU (Rx Descriptor
  Unavailable, bit 4)** and halts RX consumption, and ISR is a **write-1-to-clear latch**. The driver
  wrote `ISR = 0xffff` ONCE at bring-up, set `IMR = 0`, and never wrote the register again, so a latched
  RDU stands for the life of the boot. Servicing RX status is an obligation a polled driver inherits from
  the interrupt-driven one, and it was simply absent. `net4f_rx_service` supplies it (RX latches only, so
  `[net4c]`'s since-bring-up TOK/TER keep their meaning), on every recycle and every 4096th empty poll.
  **Boot oracle — `[net4F] RX ring pass verdict` at window close, three mutually exclusive readings:**
  `wraps > 0` ⇒ the ring recycled past one pass, defect CLOSED; `wraps == 0, RDU-clears > 0` ⇒ the engine
  did stop on a host-owned descriptor (latch was the halt; if clearing it still does not restart the ring,
  RDU is the symptom and the descriptor re-fetch is the cause); `wraps == 0, RDU-clears == 0` ⇒ the
  un-serviced latch is REFUTED and the engine is not re-fetching recycled descriptors at all.
  A `[net4F] ring WRAP #n` line fires at the wrap itself with ISR/CR/RxEnb.

  **(2) NET-4A is refuted by its own boot.** `[net4z]`'s landing scan searched the ring for the first
  buffer whose head matches `out[..16]` — but `out` is a copy of the **completed slot's** buffer, so when
  that buffer was never written `out` is the arena fill (all zeros) and the scan returns **the first
  UNWRITTEN buffer**. Once buffer[0] holds the one frame per RxEnb that does land, that index is 1 — for
  every pop, forever. Which is exactly the boot-36 signature the verdict was built on (`rx[0]→0, rx[1]→1,
  rx[2..7]→1 STUCK`). The contradiction is inside boot-36-retry, one line apart:
  `[net4m] rx[1] slot=1 len=66 … buf[0..16]=0000000000000000… nonzero=false` beside
  `[net4z] rx[1] … frame-landed-in-buffer-index=1 … per-descriptor addressing WORKS` — buffer 1 is empty
  and is simultaneously reported as the landing site. So `rx[1]→1` was a false POSITIVE and `rx[2..7]→1`
  phantom landings. **NET-4A's mechanism-(a) shape ("the NIC latches desc[1]'s address, the LAST
  descriptor of a 2-deep prefetch burst") is REFUTED**: there is no evidence of a 2-deep burst nor that
  the reused address is desc[1]'s. **NET-4C's PCIe MPS/MRRS theory was built to explain "the observed
  32-B-then-stuck signature", which never existed** — the audit + readback table stand, its motivating
  evidence is withdrawn. What survives is the older, un-artifacted NET-4m fact: exactly ONE buffer per
  RxEnb receives payload while every other completion advances OWN/len with nothing written into the ring.

  **(3) The replacement discriminator (`[net4F]`, UNCONDITIONAL, read-only, 8 pops).** Every witness this
  campaign used asked "which buffer's CONTENT looks like this frame" — unanswerable when the frame is
  absent, and its wrong answer is the NET-4A verdict. Each RX buffer is now stamped with a distinct
  **landing TAG** when its descriptor is armed (`net4f_tag`, re-stamped in `rearm_current_rx`); a buffer
  the NIC wrote no longer carries its tag. The witness reports which buffers the NIC ACTUALLY WROTE:
  `own-buffer-written=yes` every pop ⇒ per-descriptor addressing WORKS; `own=no, buffers-written=[j]`
  fixed ⇒ a genuine single-address latch, and `j` finally NAMES the reused descriptor's address;
  `own=no, buffers-written=[] (count=0)` ⇒ **the payload is not in the ring at all** — OWN/len advance
  while nothing is written anywhere, which an address REUSE cannot produce, retiring mechanism (a) on the
  wire. The three are mutually exclusive and one is true every pop. `[net4z]`'s scan is guarded to refuse
  an unwritten slot rather than manufacture a landing, and the `[net4A]` correlation now only fires on a
  real landing in a real written buffer.

  **(4) Three real descriptor defects, fixed.** RX **error status** was never read: the writeback's RES
  (bit 21) marks a frame whose length field is meaningless and we delivered it at that length anyway —
  now dropped, counted, and recycled through the same publish discipline (`rearm_current_rx`, lifted out
  so the error path cannot leak a ring slot). The **4-byte FCS was never stripped**: the C+ engine DMAs
  the CRC into the buffer and COUNTS it in the writeback length, so every frame reached smoltcp with four
  trailing CRC bytes — proven by the record, not assumed (every minimum-size pop in boots 36..44 reads
  `len=64` = the 60-byte Ethernet minimum + 4); stripped on the LAST segment with a first-pop witness
  printing raw vs delivered length and FS/LS. The **multicast hash filter (MAR0..7, 0x08/0x0C) was never
  programmed** while `RCR.AM` has been set since the first bring-up — AM admits a multicast frame only if
  its address hashes to a set bit in that table, which held reset/firmware residue; now written all-ones
  (the promiscuous bring-up value) inside the CFG9346 window and read back.
  Plus one assumption converted to a checked fact: the NET-4y RX-mode value is FAMILY-SPECIFIC
  (`RX_EARLY_OFF` bit 11, `RX_MULTI_EN` bit 14 are modern-8168 bits) and the driver read the chip-id
  register every boot without using it. `[net4F] MAC chip id` decodes `TCR[31:20] & 0xfcf` and compares
  against this bench's recorded value (TCR = `0x57100f00` ⇒ id `0x541`, the RTL8111H) — MATCH confirms the
  RX mode belongs to this part, MISMATCH says so on line one.

  **Audited and EXONERATED** (so the next arc need not re-walk them): EOR is set on the last descriptor at
  init and preserved on every re-arm, both rings; the OWN protocol's barriers are correctly placed and
  encoded (`dma_wmb` = `dmb oshst` before the OWN publish, `dma_rmb` = `dmb oshld` between observing
  OWN-clear and reading the buffer, with the OWN-carrying descriptor read before that barrier and the
  payload read after); RMS equals the advertised descriptor buffer size (2048) and the RX buffer block is
  exactly 32 × 2048, so a max-size frame cannot overrun into the TX ring at `+0x20000`; TX posts FS|LS on
  every single-buffer frame. And the RxConfig-after-ChipCmd order NET-4y introduced is exonerated by the
  record — boots 32/33 wrote RxConfig BEFORE ChipCmd and produced the identical one-buffer signature.

  QEMU cannot exercise the tegra path; the gates prove non-regression only (`UNAOS_TEGRA=1 ./arroyo check`
  — 22 cfg legs, x86_64 + aarch64 OK; `./arroyo test-arm` MISSION SUCCESS; the ten new `[net4F]` witnesses
  one-hit-grepped in the `esp-jetson` artifact, which needs `UNAOS_NET4=1` on the command line — the
  documented jetson knob set alone builds a feature line with no `net4`, so the driver is not in it).

- **NET-4G — the latch-SITE discriminator: NIC-internal address caching vs RC/iATU translation caching,
  settled by one flight. `[builds on the boot7h-flown NET-4F conviction]`**

  Boot7h (2026-08-25) flew the NET-4F tag instrument and it CONVICTED: `[net4F] VERDICT tag-proven
  single-address latch` — four consecutive completions wrote ONLY buffer 17, measured by lost landing
  tags, while ring DRAM held the correct distinct address for every slot. (The same flight REFUTED the
  RDU-latch theory by its own discriminator: RDU never latched.) But "NIC/RC-internal" still names two
  machines with fixes in different lanes: the **NIC** reusing a latched descriptor address (register/
  errata work), or the **Tegra234 RC's inbound path** collapsing correctly-issued distinct addresses
  onto one target (iATU/SMMU reprogramming). NET-4G is the instrument that names the site.

  **The experiment** (`net4g_arm`/`net4g_on_pop` in `rtl8168_tegra.rs`; UNCONDITIONAL but self-gating —
  it arms only when the `[net4F]` latch verdict fires, so a healthy NIC never runs it; one-shot per
  boot). At verdict time, the `addr` of a still-NIC-owned descriptor `NET4G_LATCH_LEAD`(=3) slots ahead
  (the **victim**) is rewritten mid-run to a **decoy** — a reserved, tag-stamped page in the same
  Normal-NC DMA window as the buffers (NC window `+0x40000`, in-page offset `+0x400`; enumerated as its
  own `[net4s]` block so its inbound reachability is proven identical to the buffers'). The in-page
  offset is load-bearing: buffer starts sit at 0/0x800 (mod 0x1000), so no offset-preserving
  translation can map the decoy onto a buffer start or vice versa. A third tag goes at the **C-site** =
  latched buffer L's 4 KiB page base + 0x400 — exactly where an offset-preserving granule collapse
  would land the decoy-addressed write. Between arm and the victim's completion, L's and the C-site's
  tags are re-stamped after every pop (fresh attribution); the decoy tag is NEVER re-stamped (only the
  victim's descriptor carries its address — its loss at any point is the datum). Two structural facts
  are leaned on: descriptor writebacks land per-slot concurrently (so no RC latch on ALL inbound
  writes), and translation structures preserve in-granule offsets.

  **Verdict vocabulary** (announced up front in the `[net4G] DECOY ARMED` line; mutually exclusive by
  decision order; emitted as `[net4G] VERDICT latch-site=…` on the victim's completion):
  `RC-SIDE` — decoy written AND interim pops kept re-hitting L ⇒ the NIC re-fetched and issued the
  rewritten address and the fabric delivered it while ring-addressed writes still collapsed ⇒ the NIC's
  address path is live and the collapse is downstream: RC/iATU convicted. `NIC-SIDE` — decoy untouched,
  L's re-stamped tag lost again (uncontaminated: next descriptor not yet complete) ⇒ the rewritten
  address was never consumed: full-address reuse inside the NIC. `RC-PAGE` — C-site written ⇒
  offset-preserving granule collapse: RC/SMMU/iATU page-translation caching convicted directly.
  `PREFETCH-DEPTH` — the victim's ORIGINAL buffer written ⇒ the NIC had already fetched the victim's
  descriptor at arm time; no site verdict, but it measures prefetch depth > lead (raise the lead, re-fly).
  Honest arms: `UNDECIDED-CLEARED` (decoy written but no interim L re-hit — the latch may have
  dissolved), `UNDECIDED-CONTAMINATED` (next descriptor already complete — two payloads share the
  attribution window), `UNDECIDED-NO-LANDING` (victim completed, no tagged site anywhere lost its tag —
  the write reached no visible DRAM; weight moves to inbound delivery loss; the ring tagged-mask is
  printed as raw data), and `UNRESOLVED` at window close (`[net4G] latch-site status` line — the window
  close is never silent about the experiment: concluded / arm-aborted / armed-unresolved / never-armed).
  Cost: one frame's payload redirected out of the ring, on a boot whose RX is already convicted broken;
  `rearm_current_rx` restores the victim's address on recycle by construction.

  **Also folded (boot7h tail): the `[net4V]` ring bracket lied for a mid-pass death.** The old bracket
  inferred wrap-ness from the popped COUNT (`popped != NUM_RX ⇒ "ring wrapped"`), so boot7h's
  `popped=5` window printed "ring wrapped" while `[net4F] wraps=0` counted the truth one line up. The
  bracket is now derived from the net4F wrap counter with three honest readings (WRAPPED / RING-DRY at
  exactly one pass / died MID-PASS) plus an impossible-state flag, and the line carries `wraps=` beside
  `popped=`.

  QEMU cannot exercise the tegra path; gates prove non-regression only (`UNAOS_TEGRA=1 ./arroyo check` —
  23 cfg legs, x86_64 + aarch64 OK, with and without `UNAOS_NET4=1`; `./arroyo test-arm` green unarmed
  and armed; the `[net4G]` witnesses + the MID-PASS bracket one-hit-grepped in the `UNAOS_NET4=1
  esp-jetson` `kernel.elf` and ZERO-hit in the un-armed one — the negative control).

### XCARVE-4 — the endgame (2026-07-20, boots 21/22)
The XCARVE writer is named and fixed. XCARVE-3's unmap converted the SNOC RAS into a precise
synchronous WRITE fault (boot-22: ESR=0x96000146, FAR=0x26b800000 = align_up(heap_hi, 8 MiB),
ELR → xusb_tegra::jb2b_attach+0xfd0 = the INLINED shared `xhci::init_pointers` scratchpad
block). Root cause: scratchpad `page_bytes` was derived from the raw PAGESIZE lowest-set-bit;
under the Tegra234 no-HCRST inherited-controller takeover PAGESIZE reads back with the
mandatory 4 KiB bit clear and garbage high bits → 8 MiB size/alignment → the allocation's
placement overshot the heap into the firewalled carveout. Fix (shared xhci/mod.rs,
platform-neutral, Peter-authorized class): clamp PAGESIZE to the spec-sane 4–32 KiB bits with
the spec-mandatory 4 KiB fallback, null/heap-bounds-guard the array, witness the heap PA.
Healthy controllers (bit 0 set) are byte-identical in behavior. Boots 13–22's RAS family =
this one store's cache line (plus diagnostics touching the same window); 425090fd fixed the
sibling instance (event ring/ERST). XCARVE-3's hole + witnesses stay armed as the standing trap.

### XCARVE-5 — the boot-23 correction (2026-07-20): the hole was silently dropped from the set
Boot-23 (XCARVE-4 aboard) faulted at the SAME FAR 0x26b800000 — symbolized to
`vugras::bisect+0x104`, ESR ISS CM=1 (a DC CIVAC). Root cause: the UEFI+FDT carveout set
alone fills MAX_CARVE=96, so the XCARVE-3 hole append at the tail was SILENTLY DROPPED;
`VUGRAS_ABOVE_HEAP_TOP` published without the hole and span B swept the unmapped window.
Fix: hole seeded at slot 0 (can never drop), MAX_CARVE 96→192, dropped-carveout overflow
witnessed loudly. RECORD CORRECTION: boot-22's ELR was mis-symbolized to jb2b_attach
(inlining-shifted nearest-symbol); its fault fired immediately after the post-heap-init
tripwire — before any XUSB attach runs — so boot-22's faulter was ALSO this sweep. The
XCARVE-4 scratchpad PAGESIZE clamp remains as hardening (real garbage-readback hazard) but
is no longer claimed as "the writer." With the hole enforced, the no-software-writer verdict
(boot-21) stands: FillWrite/fault activity at this window is any cache traffic into
firewalled DRAM our map must simply never cover.
### XCARVE-4 (shared xhci, landed via hw-jetson f81124c3) — scratchpad PAGESIZE clamp
The shared `xhci::init_pointers` scratchpad block derived `page_bytes` from the raw PAGESIZE
lowest-set-bit; a garbage readback (Tegra234 no-HCRST takeover) demanded an 8 MiB-aligned
allocation that overshot the heap into firewalled DRAM. Fix: clamp to the spec-sane 4–32 KiB
bits (xHCI 5.4.3 mandatory 4 KiB fallback), null/heap-bounds guard, heap-PA witness. No
behavior change on healthy controllers (Pi VL805 reads bit 0 set → 4 KiB, unchanged).

### NET-4V — the DHCP no-lease LOCALIZED, and the one-line window-close verdict (rtl8168_tegra.rs)

**The finding.** The Orin's DHCP no-lease is **not** a defect in the DHCP path. The standing reading —
"the OFFER passes every driver-visible check, so the drop is ABOVE the driver, in the smoltcp `dhcpv4`
socket" (boot-11) — is refuted by the R23s1 capture that produced it
(`~/unaos-bench/capture/orin-r23s1/cu.usbmodem143402.log`). In every DHCP window of that sitting the
ladder reads:

```
[net4d] rx[1] len=346 … DHCP 192.168.2.1:67->192.168.2.2:68 op=2 type=2(OFFER) xid=0x51fb1e94 vs-DISCOVER 0x51fb1e94 [MATCH] yiaddr=192.168.2.2
[net4j] smoltcp ACCEPT: IPv4 csum OK, UDP csum OK , chaddr==MAC, server-id=192.168.2.1 — the OFFER passes every smoltcp gate
[net4k] TX DHCP 3(REQUEST) xid=0x51fb1e94 (udp 68->67, 316 bytes) tx#2
[net4d] rx[2] len=346 dst=00:00:00:00:00:00 src=00:00:00:00:00:00 et=0x0000 class=other
[net4d] rx[3] len=346 dst=00:00:00:00:00:00 src=00:00:00:00:00:00 et=0x0000 class=other
NET: no lease within 5000 ms (39949772 polls) — falling back to static 192.168.1.2/24
```

`dhcpv4::Socket::dispatch` emits a REQUEST from **no state but `Requesting`**, and the socket enters
`Requesting` **only** by accepting an OFFER in `process`. So the REQUEST line is a positive proof that
smoltcp consumed the OFFER and did its job. What follows is the tell: `rx[2]`/`rx[3]` complete with
**len=346 — the ACK's length, twice — over an all-zero buffer**. The lease dies at the **ACK**, and the
mechanism is **NET-4A** (the payload lands somewhere other than the completing descriptor's buffer),
not the DHCP path. Two adjacent hypotheses are also closed by this evidence:

- **Checksum capabilities / trailing FCS (NET-4k) — ACQUITTED.** The driver hands smoltcp the frame with
  the 4-byte FCS still appended (`trailing=4 B`), but smoltcp bounds every slice by a header length
  field — `Ipv4Packet::payload()` slices `header_len..total_len`, `UdpPacket::payload()` and
  `verify_checksum()` both slice `..self.len()` — so trailing bytes never enter a checksum. The Pi's
  GENET `rx_frame_raw` does not strip the FCS either **and leases**, which settles it by differential.
- **RX filtering — ACQUITTED.** `RCR` is written `AAP|APM|AM|AB` (fully promiscuous, broadcast accepted),
  readback-witnessed by `[net4y]`. A broadcast ACK is not filtered out.

The bind seams are otherwise identical: Pi and Orin both build `Config::new(Ethernet(mac))` +
`Interface::new` and call the **same shared** `net_phy::dhcp_or_static`, over the same shared
`SmoltcpPhy` with the same `DeviceCapabilities` (Ethernet, MTU 1500, default checksum caps). Only the
`random_seed`, the static fallback, and the `now_ms` source differ — and the Orin's CNTPCT clock is
proven live by the honest `5000 ms` window bound the log prints.

**The second, independent fact the summary was already carrying unread:** `total popped` is **exactly
32 = `NUM_RX`** in *every* recorded window, across ~40 million polls of a 5 s window. The ring delivers
one full pass and then goes permanently dry.

**NET-4V — the witness.** `net4v_verdict`, emitted once at window close right after the
`[net4d window-close]` line, puts the whole ladder on one line so the next flight convicts or acquits
without a hand-correlation pass over a 2 MB log:

```
[net4V no-lease verdict] dhcp-tx: discover=N request=N | dhcp-rx: offer=N ack=N nak=N |
  ring: popped=N/32 zero-payload=N [RING-DRY after exactly one pass] => <VERDICT>
```

The verdicts are mutually exclusive and exhaustive over "no lease", so the line can never be silent
about the cause:

| Verdict | Fires when | What it convicts |
|---|---|---|
| `ACK-STARVED` | offer delivered **and** request emitted, no ACK | smoltcp EXONERATED; the lease dies at the ACK — read `zero-payload` for the NET-4A rate |
| `SOCKET-DROP` | offer delivered, **no** request | the boot-11 reading, and the only way it can be true: the drop IS in `dhcpv4::Socket::process`; `[net4j]` names the gate |
| `NO-OFFER` | discover sent, no offer delivered | wire / server / RX filter — the DHCP path was never exercised |
| `ACK-SEEN` | an ACK **was** delivered and still no lease | a genuinely NEW defect — `parse_ack`, lease/renew durations |
| `NO-DISCOVER` | nothing on the TX ladder | smoltcp never dispatched, or the bind never ran |

Go-red: on the evidence to date the next boot must print `ACK-STARVED` with `request=1 ack=0` and a
non-zero `zero-payload`. If it prints `SOCKET-DROP` instead, the DHCP path really is at fault and this
finding is wrong — one line separates them. The tallies are pure counters on paths that already ran
(read-only, no device access, unbounded so a REQUEST past `NET4K_TX_WITNESS_MAX` cannot be under-counted).

### FLOWN 2026-08-25 (boot7h) — the latch is CONVICTED by tag, buffer 17 is NAMED, and the go-red prediction took a third arm

The first flight carrying NET-4F/NET-4V (`ca80655c`; media
`boot7h-conwin-net4-20260825T2208Z-68c4758`, SRC.SHA `68c47585`, `UNAOS_NET4=1`). Capture:
`~/unaos-bench/capture/line-acm0/orin.log`, boot7h slice lines 13159–16290; **capture line numbers
are the anchor**, boot id `boot7h` throughout.

**The tag discriminator fired its second arm and finally NAMED the reused descriptor.** The first
pop was healthy; every subsequent completion's own buffer was untouched while buffer 17 was
written, four in a row:

```
14511  [net4F] rx[0] slot=0 len=60 own-buffer-written=yes buffers-written(count=1)=[0,-1,-1,-1] — the payload IS in the completed slot's own buffer -> per-descriptor addressing WORKS
14514  [net4F] rx[1] slot=1 len=60 own-buffer-written=no buffers-written(count=1)=[17,-1,-1,-1] — the completed slot's buffer was NOT written while another buffer WAS -> a real landing at a wrong index; the listed index names the descriptor address the NIC reused
14524  [net4F] VERDICT tag-proven single-address latch: 4 consecutive completions (through slot 4) wrote ONLY buffer 17 — measured by lost landing tags, not by content match, so the NET-4A artifact cannot produce it. Ring DRAM holds the correct distinct addr for every slot (net4x MATCH) ⇒ the reuse is NIC/RC-internal
```

(rx[2]/rx[3]/rx[4] at 14517/14520/14523 are byte-identical in shape to 14514, all `[17,…]`.) This
is what the tag mechanism was built to separate: measured by LOST LANDING TAGS, not content match,
so the `[net4z]` scan artifact that manufactured the NET-4A verdict cannot produce it. The
content side corroborates from the other direction: the four wrong-index pops were delivered as
frames whose bytes ARE the landing-tag stamp — `dst=4e:45:54:34:45:5f` is ASCII `NET4E_`
(`[net4t] other[0] … first32B=4e455434455f01fe…`, 14512) — i.e. the completed slots' unwritten
buffers, read back with their arm-time stamps intact. **The reuse is NIC/RC-internal; the driver's
ring DRAM is correct for every slot.** Which mechanism *below* the driver (RC inbound path vs NIC
descriptor cache) is the next arc's question, not this capture's answer.

**The ring-pass oracle took its third reading — the un-serviced-latch theory is REFUTED on the
wire.** Capture 14528: `[net4F] RX ring pass verdict: pops=5 NUM_RX=32 wraps=0 RDU-clears=0
RXOVW-clears=0 CR=0x0c RxEnb=1 ISR=0x0084 — one pass only, and RDU NEVER latched … the engine
stops without reporting descriptor-unavailable, so it is not re-fetching the recycled descriptors
at all`. `net4f_rx_service` was live and had nothing to clear: the one-pass halt is not the ISR.RDU
latch this entry hypothesized. That fix stays (it is an obligation regardless), but the halt's
cause moves down the stack with the latch conviction above.

**The NET-4V verdict printed a third arm, not either predicted one.** The go-red paragraph above
named `ACK-STARVED` (this finding right) vs `SOCKET-DROP` (this finding wrong). boot7h printed
neither — capture 14529:

```
[net4V no-lease verdict] dhcp-tx: discover=1 request=0 | dhcp-rx: offer=0 ack=0 nak=0 | ring: popped=5/32 zero-payload=4 [ring wrapped] => NO-OFFER: a DISCOVER left the NIC and no OFFER was ever delivered — wire / server / RX filter; the DHCP path above the driver was never exercised
```

`NO-OFFER` neither confirms nor refutes the ACK-starvation reading: no OFFER was delivered *at
all* this sitting (`[net4d window-close] … arp=1 dhcp=0 … other=4`, 14527), and with the ring
latched onto buffer 17 after pop 0, any OFFER that did arrive would have landed there as
zero-payload garbage — the latch is upstream of the DHCP question and must fall first. The boot
fell back and bound: `no lease within 5000 ms … falling back to static 192.168.1.2/24` (14525),
smoltcp `Interface BOUND … link UP` (14540), `ORIN-NET-4 DONE` (14541).

⚠ **One witness defect surfaced by this flight, recorded not fixed: the net4V bracket lies when
the wire is quiet.** The line above carries `[ring wrapped]` while `[net4F] RX ring pass verdict`
on the same boot says `wraps=0`. The bracket is a two-arm check
(`rtl8168_tegra.rs::net4v_verdict`): `rx_count == NUM_RX` prints `RING-DRY after exactly one
pass`, *anything else* prints `ring wrapped` — written when every recorded sitting popped exactly
32. boot7h popped 5 (a quiet wire: one ARP + four latch-garbage pops in the 5 s window), which is
neither dry-after-one-pass nor wrapped, and the else-arm mislabels it. `[net4F]`'s `wraps=` is the
counted truth; the bracket needs a third arm (`window closed before one pass`) keyed on
`rx_count < NUM_RX`.

**The smaller fixes all read back clean on their first flight:** MAR all-ones readback `[MATCH]`
(14500), chip id `TCR=0x57100f00 xid=0x541 … RTL8111H class [MATCH]` (14502) so the NET-4y RX mode
is the right family's, and the FCS strip witness on the first writeback: `raw-len=64
delivered-len=60 (FCS stripped)` (14508) — the four CRC bytes no longer reach smoltcp.

Spec rows for `[net4F]`/`[net4V]`/`ORIN-NET-4 DONE` were added to
`unaos/scripts/specs/jetson-sync1.spec` in this fold (PENDING/OPTIONAL — `net4` is knob-gated, so
the healthy-terminus rows must never become REQUIREs; the argument is at the rows).

### NET-5 render11 fold (orin 23, 2026-09-08) — the no-lease was TWO defects in OUR read path

render11 flew the NET5IDX read site with the RJ45 cabled and still did not lease. The wire named both
causes, and neither is the NIC:

```
[net5T] rx[3] slot=3 len=62  … shadow-mask=0x00020000 (first=17) slot_expected=3 slot_read=17 verdict=REFETCH-WRONGSLOT
[net4d] rx[4] len=62  dst=4c:bb:47:25:49:c8 src=9c:69:d3:28:6e:f4 et=0x0800 class=udp-other
[net5T] rx[4] slot=4 len=342 … shadow-mask=0x00000000 (first=-1)  slot_expected=4 slot_read=-1 verdict=NOWHERE
[net4t] other[0] len=342 … first32B=4e455434455f04fb4e455434455f04fb0000…
```

1. **The length did not move with the frame.** `len` comes from the COMPLETING descriptor's writeback;
   the bytes come from wherever the NIC wrote them. On a divergent read those describe two different
   frames. Pop 3 completed slot 3 with `len=62` over the buffer that held a 342-byte frame — and that
   frame is unicast **to our station MAC**, from the router, IPv4/UDP: the DHCP OFFER. `decode_dhcp`
   needs the 236-byte BOOTP header plus the magic cookie, so a 62-byte OFFER files as `udp-other` and
   `offer=0`. **Fix:** `net5_frame_len_from_headers` — on a divergent read the length is derived from
   the frame's own L2/L3 headers (VLAN peeled), with the descriptor length as the fallback.

2. **RESTAMP-ALL destroyed the unconsumed landing.** `net5_on_pop` re-stamped all 64 buffer heads at
   the end of every pop, ~100 µs of uncached scanning AFTER the read site had already chosen its frame.
   Anything the NIC delivered inside that window had its Ethernet header overwritten with a landing tag
   and became indistinguishable from an untouched buffer — which is pop 4 above: the OFFER's own
   writeback (`len=342`) over a shadow block whose tags were all intact, so the read site returned
   nothing, the caller fell back to the completing slot's untouched original buffer, and 342 bytes of
   `net4f_tag(4)` (`"NET4E_" + 0x04 + 0xfb`, twice — the `[net4t]` line above, verbatim) went to
   smoltcp. **Fix:** consume-on-read. A landing tag now means "this buffer is FREE"; a missing tag
   means "this buffer holds a frame no pop has delivered yet". `net5_consume`, called by the pop path
   immediately after the frame copy, re-stamps exactly the one buffer this pop delivered from and
   nothing else — `net5_on_pop` is read-only now and scores its arm off the masks the read site
   recorded — so the sticky-tag artifact stays gone (a landing is cleared when,
   and only when, it is read) while an unread landing can no longer be destroyed. A completion with
   nothing to deliver anywhere now recycles the descriptor and reports `None`, the same discipline the
   RES error path already used, instead of manufacturing a frame out of instrument bytes.

Two instrument corrections ride with it. `zero-payload=` stopped lying: on a `net5` boot the original
buffer of every slot ≥ 1 is unwritable by construction (`net5_arm` re-points those descriptors), so the
old counter reported `4/5` as an artifact of the probe itself; it now counts completions for which no
buffer in EITHER block held a frame. And `net5_read_src` no longer refuses a pop with two or more
unread landings — under consume-on-read a refusal would strand a frame permanently, so it takes the
lowest index and publishes the backlog as `[net5T] … unread=`.

**What is NOT fixed, and is not ours.** The NIC resolves every re-pointed descriptor's payload to
descriptor **17**'s buffer address — the same INDEX at every placement the driver has used: `0x268018800`
in the boot7h high window and `0x80018800` on the net4-only low boot are both `window+0x18800`, two GiB
of layout apart (`docs/dev/evidence/orin16/NET5.md` §3, C2), and with the shadow armed it resolves to
`0x80058800` = `shadow+0x8800` — while its OWN/len writeback advances
0,1,2,3,4 in ring order. `REFETCH-LIVE` is therefore expected to stay 0 and `REFETCH-WRONGSLOT` high;
the driver's job is to deliver correctly THROUGH that reuse, which is what the two fixes above do.
`STALE-ORIG=0` still acquits the NIC's DMA of holding a pre-re-point address.

**Gates.** `[net5F]` (new) needs THREE knobs:

```
UNAOS_GICV3=1 UNAOS_NET4=1 UNAOS_NET5=1 ./arroyo test-arm
```

`UNAOS_GICV3` is not decoration. `net4_bringup`'s virt call site sits inside `main.rs`'s
`if unaos_kernel::arch::gic::is_v3()` block and `./arroyo test-arm` boots `virt` at gic-version=2
unless that knob is set, so the two-knob run exits 0 with **no `[net5F]` line anywhere on the wire** —
a green that means nothing. That was measured, not assumed, and it is why this paragraph names the
command. Go-red is proven the same way: mutating the IPv4 arm to return a fixed length reproduces
render11's own number, `[net5F] MISMATCH: derived=Some(62) expected=Some(342)`, and takes `test-arm`
itself to exit 1; reverting returns `checks=7 failures=0 => PASS`.

It drives `net5_frame_len_from_headers` on QEMU virt with the render11 shapes —
the 342-byte OFFER, the same frame 802.1Q-tagged, ARP, IPv6, a landing-tag buffer that must refuse, and
two out-of-range IPv4 total-lengths — and prints `checks=N failures=0 => PASS`. It is the only part of
the fix a board-less machine can run: the pop path is in `mod metal` (`cfg(tegra)`) and needs a Tegra234
RC, the DesignWare inbound iATU and an RTL8168 that latches one payload address; virtio-net and e1000
land every payload in the completing descriptor's own buffer, i.e. exactly the case the defect does not
occur in, so a virtio/e1000 leg would be green on the broken code and the fixed code alike. The matrix
row `arm-net5-virt` was added because `net5` was carried by exactly one leg (`arm-tegra-tcurx`) and that
leg carries `tegra` too, so every `cfg(all(net5, not(tegra)))` site — the fixture included — compiled on
no leg of `./arroyo check`.

## PH-3 — is the aarch64 block-write path "fully polled emmc2"? (verdict: **premise FALSE**)

An answer owed to the pi4 lane, which was deciding on the `fs/fat.rs` `FAT_MUTATION` span
justification. **This section changes no behavior** — it records the traced facts. Any change to
aarch64 storage dispatch belongs to the pi4 lane.

### The claim under test

`fs/fat.rs:581-585` (the `FAT_MUTATION` doc comment) justified holding an IRQ-masked lock across
block I/O with: *"the aarch64 storage path is fully POLLED (an emmc2 busy-poll on metal; a spin-loop
under the QEMU raspi4b/virt models, which deliver no timer IRQ so `hlt` degrades to a spin)"*, and
`fs/fat.rs:600-601` restated it as *"the aarch64 I/O is polled … a couple of bounded polled sector
transfers"*. Both halves are false as written.

### Citation chain (traced 2026-07-27)

1. `fs/fat.rs:602-610` — `with_fat_lock` is `#[cfg(target_arch = "aarch64")]`: **no `baremetal`
   gate**. It wraps `f()` in `arch::without_interrupts`.
2. `arch/aarch64/mod.rs:313-331` — `without_interrupts` does `msr daifset, #2` (mask I) around the
   closure and restores DAIF. So the lock hold is IRQ-masked on **every** aarch64 build.
3. `fs/fat.rs:568-573` — `write_sector(BlockSource::Default, ..)` calls
   `drivers::block::write_block`.
4. `drivers/block.rs:210-232` — `write_block` routes to `emmc2::write_block_512` **only** under
   `#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]` **and** only when the runtime
   `BACKEND` atomic reads `BACKEND_SD`. Otherwise it falls through to the xHCI BOT `WRITE(10)` body.
5. `drivers/block.rs:22-25` — `BACKEND` initializes to `BACKEND_XHCI`; `drivers/block.rs:175-178`
   `register_sd` is the **only** writer that flips it to SD.
6. `drivers/emmc2.rs:400-427` — `register_sd` fires only from `finish()`, i.e. only after a
   successful `try_init` on one of the two bases. No card / failed init → the driver prints
   *":: M6g: no SD card on either base — no block device registered ::"* and `BACKEND` stays xHCI.
7. `drivers/mod.rs:1-2` — `pub mod pci;` and `pub mod xhci;` are declared with **no arch cfg**.
8. `arch/aarch64/pci.rs:37,94-125` — the aarch64 `pci::init` scans for xHCI and installs
   `XHCI_CONTROLLER`; `main.rs:764-765` calls it under `#[cfg(not(feature = "skip_xhci"))]` only —
   no arch gate.
9. `drivers/xhci/mod.rs:5596` → `drivers/block.rs:150-160` — a USB stick's enumeration calls
   `publish_usb_geometry`, which claims the global `BLOCK_DEVICE` whenever `BACKEND != BACKEND_SD`.

**Therefore, two live aarch64 configurations put the xHCI BOT pump inside the IRQ-masked
`FAT_MUTATION` span:**

- **aarch64 non-`baremetal`** (QEMU `virt`): `emmc2` is not even compiled (`drivers/mod.rs:16-18`),
  `write_block` has no SD branch at all, so BOT is the **only** path — while `with_fat_lock` is
  still a real IRQ-masked lock.
- **aarch64 `baremetal` with no usable microSD**: `main.rs:316-317` runs `emmc2::probe()` before
  `arch::pci::init` (`main.rs:765`), so a *successful* card init does win the race — but a failed
  one leaves `BACKEND_XHCI`, and a later-enumerated USB stick then owns `BLOCK_DEVICE`.

### The second false half — "no timer IRQ, `hlt` degrades to a spin"

- `arch/aarch64/mod.rs:236-243` — `hlt()` issues a real `wfi` whenever `timer::is_live()`; it
  poll-spins **only** when timer liveness was never confirmed.
- `drivers/xhci/mod.rs:5348-5350` — the BOT pump's own doc says *"On x86 / Pi / aarch64-virt … `hlt()`
  waits for an interrupt (HLT / WFI with a live timer)"*. That is the direct contradiction.

### Why the *conclusion* nevertheless survives (for a different reason)

The span is still safe on aarch64, but not because the I/O is polled:

- `wfi` **wakes on a pending physical interrupt even with PSTATE.I set** (stated at
  `arch/aarch64/mod.rs:237-239`), unlike x86 `hlt` under `IF=0`, which is exactly why x86 is
  excluded. So masking does not deadlock the pump.
- `drivers/xhci/mod.rs:5355-5400` — `pump_until_bot_done` drains the event ring by **polling**
  (`drain_event_ring_once`), not from an IRQ handler, and is bounded by a `now_cycles`/
  `hw_wait_budget` **wall-clock deadline**, not an iteration count. `now_cycles` (CNTVCT) advances
  with the timer masked.
- The pump calls `crate::hlt()`, never a scheduler yield — so the "no scheduler yield" half of the
  original justification does hold.

### Verdict

**FALSE.** The stated premise ("the aarch64 storage path is fully polled emmc2") is not an
invariant of any aarch64 build; the xHCI BOT path is reachable under the IRQ-masked lock on
aarch64-virt always, and on Pi metal whenever the microSD does not register. The safety conclusion
is still correct, resting instead on (a) `wfi` waking with PSTATE.I set, (b) a polled event-ring
drain, and (c) a wall-clock-bounded pump. `fs/fat.rs`'s comment has been corrected to state that
real invariant. **No dispatch behavior was changed** — the pi4 lane owns any decision about whether
a `baremetal` build should refuse the BOT fallback for `BLOCK_DEVICE`.
## SOURCE-ALONG — the pi4 boot media carries its own source (`SRC.TGZ` / `SRC.SHA`)

The first rung of the self-hosting ladder: **every UnaOS pi4 boot image carries the exact source tree
that built it**, so a running system — and the ledger — can always answer *"what code is this"* without
reference to an external checkout.

### The FAT32 root contract

`unaos/scripts/make-pi-img.sh` writes two files into the boot partition's FAT32 root, alongside
`kernel8.img` / `start4.elf` / `fixup4.dat` / `bcm2711-rpi-4-b.dtb` / `config.txt` and the EL0 fixtures
(`HELLO.BIN`, `K2OWN.BIN`, `K2IMP.BIN`, `MIDDEN.BIN`, `SCRATCH.BIN`, `GROW.BIN`, `ELFHELLO.ELF`,
`VUG.ELF`, `STAT.ELF`):

| File | Contents |
|---|---|
| `SRC.TGZ` | gzip'd tar of the repository source — **excluding** `target/`, `.git/`, and everything `.gitignore`'d. Paths are repo-root-relative (`unaos/…`, `libs/…`), no leading `./` and no wrapper prefix directory. |
| `SRC.SHA` | Exactly one line: `<sha256>  SRC.TGZ` — the `sha256sum -c` / `shasum -a 256 -c` format, checkable in place from the FAT root. |

Both names are 8.3-clean, so the kernel's read-only FAT reader can name them without long-filename
support, and neither collides with any existing fixture. They ride MBR partition 1 (type `0x0C`); the
unafs volume on partition 2 (type `0x7f`) is unaffected.

### Determinism contract

**Same source tree in ⇒ same `SRC.TGZ` bytes out**, on any host, from any branch, at any clock time.
This is what makes `SRC.SHA` a usable ledger identity rather than a build nonce. The mechanism:

- **Content set comes from git**, not from an exclude list — so `target/`, `.git/` and every
  `.gitignore`'d path are excluded by construction and cannot drift out of sync with the ignore rules.
- **Dirty worktrees are archived as they are, without stashing and without touching the real index.**
  `git read-tree HEAD` + `git add -A` against a throwaway `GIT_INDEX_FILE`, then `git write-tree`, names
  a tree object built from the *working tree* (uncommitted edits and untracked-but-not-ignored files
  included). On a clean worktree that tree is bit-identical to `HEAD^{tree}`, so clean and dirty take one
  code path with one set of guarantees.
- **`git archive` of a TREE, never a commit-ish.** Archiving a commit injects a `pax_global_header`
  carrying the commit sha, which would make the same source hash differently from two branches. Entries
  come out sorted, uid/gid 0, mode-normalized.
- **`--mtime=@315532800`** (1980-01-01 UTC, the FAT epoch) pins entry timestamps. Note the sharp edge
  found here: git's approxidate does **not** parse `@0` and silently falls back to *now*, which makes the
  archive look deterministic only within a single second. Any pinned mtime must be verified, not assumed.
- **`gzip -n`** (no name, no timestamp in the gzip header), applied to the tar **as a file**. Streaming
  `git archive | gzip` was measured to emit different deflate block boundaries run to run.
- **Non-git source trees** — e.g. an image rebuilt from an unpacked `SRC.TGZ`, the next rung of the
  ladder — fall back to GNU tar's `--sort=name --mtime --owner=0 --group=0 --numeric-owner` over an
  explicitly-built, `LC_ALL=C`-sorted member list (`--no-recursion`), which reproduces both the
  determinism and the `./`-free entry naming of the git path. The one honest gap: with no repository
  there is no `.gitignore` to consult, so that branch prunes `.git/` and `target/` by name only. If
  neither git nor a GNU tar is available the build **fails loudly** rather than shipping an image whose
  `SRC.SHA` would be a lie; `UNAOS_NOSRC=1` is the acknowledgement.

### Capacity — checked, never truncated

The image is **64 MiB**: 56 MiB FAT32 boot partition (54.1 MiB usable after 2 FATs + reserved at 512-byte
clusters) plus the 8 MiB unafs tail. Measured payload is ~10.6 MiB — ~5.3 MiB of boot set and fixtures
plus ~5.3 MiB of `SRC.TGZ` from a 19 MiB working tree — so **this arc did not need to grow the image**.
Before formatting anything, `make-pi-img.sh` sums the staged payload plus `SRC.TGZ`/`SRC.SHA` against the
FAT partition size less a 4 MiB metadata slack, and on overflow aborts with a message naming the
`size_mb` argument in `arroyo`'s `make-pi-img.sh` call. A too-small volume is a build failure, never a
silent `mcopy`/`ditto` truncation.

The check is backed by a **readback**: once the volume is written, `SRC.TGZ` is read back *out* of it
(`mcopy ::/SRC.TGZ` on Linux, off the mountpoint on Darwin) and re-hashed against `SRC.SHA`. A FAT that
dropped or truncated the payload fails the build with a `SOURCE-ALONG readback MISMATCH` line naming both
hashes — it can never reach a flashed card. This is also the `./arroyo kernel8` gate's assertion, made
self-checking rather than left to a manual `mdir`.

### Default ON, including for tests

`kernel8` and `kernel8-test` both carry the source. A test image whose FAT contents differ from a flashed
image is exactly the drift this arc removes, so the knob is negative: **`UNAOS_NOSRC=1`** skips the block
(printing a "image will NOT carry its source" warning to stderr) and is the only way to get an image
without it. Measured cost on this tree: **+1.3 s wall** and
**5.24 MiB** (1.83 s vs 0.49 s, readback included), against a 5 s/cycle bar that would have justified making it opt-in for tests — it does not
come close, so the default stands.

### Host portability

Both host branches of `make-pi-img.sh` carry the pair: Darwin `cp`s it into the private mountpoint after
`ditto`, Linux `mcopy -o`s it into the FAT image after the staging tree. In both cases the files are held
in a scratch dir and copied in explicitly — `make-pi-img.sh` never mutates the staging directory it is
handed. `UNAOS_SRC_ROOT` overrides the source tree, which otherwise resolves to the repo root two levels
above the script.

## PI-NOBM — the `pi`-without-`baremetal` feature combo is unsupported (verdict: **unreachable**)

An open question carried over from the x86 seat: `UNAOS_PI=1 ./arroyo check` fails the aarch64 leg with
18 errors, all variations of "cannot find `sched` in `arch`". This section records the investigation and
the decision **not** to change the gate.

### What the gate actually says

`crates/kernel/src/arch/aarch64/mod.rs` compiles the kernel-thread scheduler under:

```rust
#[cfg(any(
    feature = "baremetal",
    all(target_arch = "aarch64", not(feature = "pi"), not(feature = "tegra")),
    all(target_arch = "aarch64", feature = "tegra")
))]
pub mod sched;
```

Three aarch64 configurations get `sched`: anything `baremetal` (the Pi 4 metal path), the QEMU `virt`
path (neither `pi` nor `tegra`), and the Orin `tegra` path. The fourth — `pi` **without** `baremetal` —
is the one combination the `not(feature = "pi")` arm deliberately excludes. Its unconditional consumers
(`selftest.rs`, `shell.rs`, and the aarch64 `mod.rs` re-export) then fail to resolve, which is the whole
of the 18-error cascade. Nothing is subtly broken: `sched` is simply not compiled, and `rustc` says so
with an explicit "found an item that was configured out" note pointing at the gate.

### Is the combo reachable?

**No.** `arroyo` composes the two features from disjoint places:

- The general `_feats` accumulator adds `pi` from `UNAOS_PI=1`, and **never** adds `baremetal`.
- `baremetal` is set only inside `kernel8()`, whose `K8_FEATS` is **curated** — it starts at
  `baremetal,skip_xhci` and takes no input from `_feats`, so it never carries `pi` either.

So the two features are produced by mutually exclusive code paths, and on the `kernel8`/`kernel8-test`
path `UNAOS_PI=1` contributes no cargo feature at all (`baremetal` already implies the Pi target). Every
documented `UNAOS_PI=1` invocation in `docs/env-knobs.md` pairs it with `kernel8` or `kernel8-test`; a
sweep of `docs/`, `scripts/`, `CLAUDE.md` and `HARDWARE-BRINGUP.md` found **no** documented or scripted
invocation that puts `pi` in front of a non-`kernel8` target. The failing combo is reachable only by
typing `UNAOS_PI=1` at `check`/`arm`/`test-arm`/`esp-arm` by hand, and no such build has a Pi boot path
to run — `pi` alone selects the aarch64 UART policy, not a platform.

### Provenance

Not a merge regression. The identical 18-error failure reproduces at `e860181a` (the pre-merge `hw-pi4`
tip) with the same error sites and the same gate text; the gate has read this way since `1ffaf6cf`
(SMP M3a), widened only by `c82ddf9b` (JC3, `virt`) and `1e010597` (JM6, `tegra`). `UNAOS_WITNESS=1` is
incidental: `pi` alone already fails with 16 of the 18, and the `witness` feature only adds the last two.

### Decision

**The gate stands and the code is unchanged.** Adding `feature = "pi"` to the `any(...)` list would
compile a scheduler into a configuration that has no boot path to run it, trading a loud, accurate
compile error for a silently-buildable artifact nobody flashes. `pi` without `baremetal` is an
**unsupported combination**; the honest compile failure is the intended behaviour. Treat
`./arroyo kernel8` / `kernel8-test` as the only supported carriers of `UNAOS_PI=1`.

## JETSON-EL0 — the EL0/userspace chain on the Jetson Orin Nano (Arc M1b, `UNAOS_TEGRA_EL0`)

### Where M1a left the tegra path

Through M1a the Orin reached EL1 and the scheduler: `mmu_tegra::init` installs the kernel's own
translation regime, `boot_tegra::drop_to_el1` drops EL2 → EL1 onto the EL1-precise table `L1_EL1`, and
`tegra_early_stop` ends in `sched::run_capstone_boot_core`. It never reached EL0. The reason was not a
missing feature flag but a missing half of the machinery: every EL0 consumer —
`arch::aarch64::syscall`, `arch::aarch64::bus`, and `sched`'s `spawn_user*` / `user_task_trampoline` /
slot-teardown arms — was gated `#[cfg(feature = "baremetal")]`, because the per-task address-space
slots they consume live in `arch/aarch64/boot.rs`, which is BCM2711 MMU code end to end (it owns the
Pi's `L1`, builds the whole identity map, performs its own EL2 → EL1 drop and turns the MMU on).

`tegra_el0` supplies the missing half and widens exactly those gates. It implies `tegra`. Default OFF:
every widened gate reads `baremetal` again, the new module is not compiled, the spawn block vanishes,
and the jetson media is byte-identical to baseline.

### The port: `arch/aarch64/mmu_tegra_el0.rs`

The M6d slot system re-implemented against the tegra EL1 regime, exposing the same public shape
`boot.rs` exposes. Per-slot private L1/L2/L3 branches, ASIDs 1..=8, all user leaves `nG`, and the same
W^X leaf recipe (code = read-only at both ELs + EL0-executable + PXN; data = EL0/EL1-RW + UXN|PXN).
`SCTLR_EL1.WXN` is left exactly as `boot_tegra` set it — the recipe is WXN-compatible by construction,
since no leaf is ever both writable and executable.

It diverges from `boot.rs` in three places, each forced by the platform:

1. **The user window cannot live in GiB 0.** The Pi demotes `L1[0]` to a table and identity-maps a BSS
   `USER_REGION` inside it. On Tegra234 the low 1 GiB is the **Device** window — UARTC, the GIC-600 and
   the rest of the peripheral MMIO. Since `build_slot` copies the root table per slot and patches the
   user entry, patching `L1[0]` would swap the kernel's own UART out from under it the moment a slot
   root went live in `TTBR0_EL1`. The window therefore occupies an otherwise-unused 1 GiB entry —
   `USER_GIB = 480`, VA `0x78_0000_0000` — chosen to sit above every address the kernel can map
   (`map_mmio_window`/`map_fb_region` map identity under a 64 GiB output ceiling, or ~200 GiB of PCIe
   ECAM with `pcie3`) and below the 512 GiB / 39-bit VA ceiling `TCR_EL1.T0SZ = 25` gives. `install`
   **verifies** the entry is invalid before claiming it rather than asserting it in a comment.
   Consequence: user VA ≠ backing PA, so every kernel-side write goes through `slot_backing_ptr` (the
   identity-mapped PA), never the user VA.

   The root table is obtained by reading the **live `TTBR0_EL1`** (ASID field stripped) and latching it
   in `BOOT_ROOT`, not by exporting `mmu_tegra`'s private `L1_EL1`. That is better on the merits — it is
   the root the hardware is actually walking, so it cannot drift from what `boot_tegra` installed — and
   it means **`mmu_tegra.rs` is not modified by this arc at all**. It is latched once rather than re-read
   on demand because `boot_ttbr0()` is called from `teardown_user_slot`, where the calling core's live
   `TTBR0_EL1` may be a *slot* root; a fresh read there would hand teardown the very address space it is
   trying to leave.

2. **The backing comes off the heap, not BSS.** Putting it in BSS would be a live bug: `mmu_tegra`
   **unmaps** the SNOC-firewalled carveout windows (the XCARVE-3/6/8/9 set), and BSS is placed wherever
   the linker put the image with nothing keeping it clear of them — a backing frame inside a hole has
   no translation, so the first EL0 touch would fault. The heap is already vetted (`select_heap_region`
   seats it clear of every hole), so backings are `alloc_zeroed`ed from it, as the xHCI structures are.
   `carveout_overlaps` re-checks each backing against the live hole set anyway and refuses the
   allocation on a hit, so the dependency on another module's invariant is checked rather than assumed.

3. **The ASID grant issues a conservative TLBI.** `boot.rs` argues no TLBI is needed on a fresh ASID.
   That argument is sound on the A72 and probably sound on the A78AE — but "probably" is doing real
   work in it, the Orin has its own errata surface (`mmu_tegra::a78ae_errata_probe`), and this chain is
   metal-owed and un-QEMU-able, so a latent stale-TLB bug would surface as an unreproducible bench
   fault. One broadcast `tlbi aside1is` per slot grant costs nothing on a per-launch path and makes the
   grant's correctness independent of the teardown argument. Deliberate; do not remove without metal
   evidence.

One hazard is **sharper** here than on the Pi. Per-slot roots freeze the kernel map at copy time, and
`mmu_tegra` has three routines that edit `L1_EL1` after boot — `map_mmio_window`, `map_fb_region`,
`install_net4b_nc`. Today the EL0 chain comes up at the very end of `tegra_early_stop`, after all three
have run, so no live slot can miss a window; **a future arc that maps an MMIO window later than the
first slot build must mirror it into every live slot L1.** (The carveout L2 splits are safe by
construction — those L1 entries are copied as pointers into `L2_POOL_EL1`, so slots share the tables
rather than snapshotting them.)

### PAN — a load-bearing precondition that holds by configuration, not by absence

`syscall::setup()` copies `USER_BLOB` in through the shared window's user VA, `sys_write` **reads** the
caller's message buffer, and `probe_slot_isolation` does real EL1 loads of a user VA. All three need
EL1 to be able to touch EL0-accessible pages. `boot.rs` justifies that with "the PAN-less A72" —
literally true there, since Armv8.0 has no PAN.

**That justification does not transfer.** The Orin's Cortex-A78AE is Armv8.2 and has PAN. The accesses
are still legal, but for a more fragile reason: two configuration facts currently set in `boot_tegra`.

* `SPSR_EL2 = 0x3c5` at the EL2 → EL1 `eret`. Bit 22 (PAN) is clear, so the kernel lands at EL1 with
  `PSTATE.PAN == 0`.
* `SCTLR_EL1.SPAN` (bit 23) is set in `SCTLR_EL1_VAL`, meaning `PSTATE.PAN` is left **unchanged** on
  exception entry to EL1 — so the `SVC` from an EL0 task arrives with PAN still 0.

**STOP tripwire.** Clearing SPAN, or setting SPSR_EL2 bit 22, turns every one of those accesses into a
permission fault — presenting as an EL0 program that "mysteriously" faults inside the kernel, with
nothing in the symptom pointing at PAN. If a future arc wants PAN enforcement (a genuine hardening
win), the right move is to gate those specific accesses behind `AT S1E1RP`-style checks or explicit
`msr PAN, #0` windows, not to leave the dependency implicit. Recorded because it was previously written
down nowhere.

### The facade: `arch::aarch64::uslots`

Two modules implement one user-address-space API: `boot.rs` for the Pi, `mmu_tegra_el0.rs` for the
Orin. `mod.rs` re-exports whichever the active feature selects. This is what let the EL0 chain reach
the Orin without editing a line of logic in either consumer — `syscall.rs`'s 308 call sites and
`sched.rs`'s 5 changed **module path only** (`super::boot::` → `super::uslots::`).

### Call-site placement, and why it is not where the arc brief put it

The brief specified the spawn before `timer::set_not_live()`. It cannot go there. The user window hangs
off `L1_EL1`, which is not the live root until `boot_tegra::drop_to_el1` installs it; a pre-drop
`syscall::setup()` would copy `USER_BLOB` through a user VA that translates to nothing under the EL2
`L1` and fault into the Part-C vector. `set_not_live()` is on the very next line after that drop, so
"after the drop" is necessarily "after the disarm". Nothing is lost: the disarm retires the timer
**interrupt** (CNTP_CTL=0 at the drop), while the verdict's bound is CNTPCT, which free-runs. The block
sits after `exceptions::install()` — that is what puts the real `VBAR_EL1` in place for the `SVC` the
EL0 task takes; `mmu_tegra::arm_el1_fault_vector()` is a syndrome-printing landing vector, not a
syscall handler.

### What this arc claims, and what it does not

The **first rung only**: one EL0 task (`el0-hello`, the `USER_BLOB` payload), one `SYS_WRITE`, exit 0.
`syscall::tegra_el0_verdict` asserts `exited_ok == 1` with `exited_err`, `killed_expected` and
`killed_unexpected` all zero — the three zero terms are load-bearing, so a hello that faulted and was
killed reads FAIL rather than passing on "something terminated". The Pi's `verdict` is deliberately not
reused: it demands the full M6b split (`exited=1 killed=3`), and this boot spawns no fault fixtures, so
it would report FAIL on a correct machine. EL0 **fault isolation** on the Orin is a later rung.

Witness lines:

```
:: TEGRA-EL0: user window installed — VA 0x7800000000 (L1_EL1[480]), backing PA <pa>, 8 slots ::
:: TEGRA-EL0: el0-hello spawned at EL0 (boot core), verdict armed — entry <va> sp <va> ::
:: TEGRA-EL0: el0-hello round-trip -> PASS ::
```

### Verification status

`./arroyo check` is green for both arches knob-off (`UNAOS_TEGRA=1`) and knob-on (`UNAOS_TEGRA_EL0=1`).

**Byte-identity: the substantive property holds; the literal sha256 test does not.** Measured against a
from-scratch `UNAOS_TEGRA=1 ./arroyo esp-jetson` build of the pre-arc tree (baseline `9616bc7f…`,
reproduced twice — once fresh, once by reverting a dirtied tree back to HEAD, so the harness itself is
known-good):

| segment | contents | result |
|---|---|---|
| `R-X` | **all executable code** | **bit-identical** |
| `RW-` (both) | initialised data + BSS image | **bit-identical** |
| `R--` | ELF headers, `.dynsym`/`.dynstr`/`.symtab`/`.strtab` | differs |
| whole file | `sha256(kernel.elf)` | `2f6985a6…` ≠ baseline |

The differing segment carries no code. The symbol **name sets are identical** in both `.dynsym` and
`.symtab` (a set-diff of both tables returns zero differences); what changed is the linker's
string-table *packing* — `.strtab` came out 44 bytes shorter, i.e. LLD tail-merged the same strings
differently. So the shipped instructions and data are provably unchanged, and only link metadata moved.

Two things fell out of chasing this that are worth keeping:

* **A 35-line inline block in `main.rs` really did move the media hash**, exactly as the RAST-TEGRA
  comment warns, by shifting `panic::Location` line numbers into rodata. The fix is the established
  convention — tail-defined helper, same-line call, zero added lines before any Location — and with it
  `main.rs` alone rebuilds to the baseline hash *exactly*. That part of the byte-identity law is real
  and was verified, not assumed.
* **A pure append to `mmu_tegra.rs` of 30 fully `#[cfg(feature = "tegra_el0")]`-gated lines also moved
  the whole-file hash** (reproduced twice), with `.text` bit-identical — the same metadata-only effect.
  That edit has since been removed entirely (see the `BOOT_ROOT` note above), so it is moot for this
  arc, but it is recorded because it means **`sha256(kernel.elf)` is a stricter test than "the shipped
  code is unchanged"**, and a future arc that trips it should compare PT_LOAD segments before
  concluding it has a real regression.

**QEMU cannot exercise any of this**: the `tegra` feature has no QEMU model (the virt gate is a
different machine with a different MMU regime and no Tegra234 carveouts), so the round-trip witness is
**metal-owed on an attended bench**. Note also that the `nG` isolation probe (`probe_slot_isolation`) is
structurally meaningless under emulation — QEMU models no TLB and re-walks every access, so it always
returns `true`; its verdict counts only on silicon.

### Build dependency: `target/user_blob.bin`

An armed jetson image compiles `syscall.rs`, which `include_bytes!`es `target/user_blob.bin` (the
el0-hello payload). That artifact is produced by `build_user_blob`, which before this arc ran **only**
from the Pi `kernel8` path — so the first `UNAOS_TEGRA_EL0=1 ./arroyo esp-jetson` in a tree that had
never built a Pi image failed outright with `couldn't read .../target/user_blob.bin`. An in-tree build
with a stale blob left over from an earlier Pi build masks this, which is exactly why it needed wiring
rather than luck. The block was lifted verbatim out of `kernel8()` into `build_user_blob()` (both now
call it) and `esp_jetson` invokes it **only when `tegra_el0` is armed** — the disarmed path does not
compile `syscall.rs`, so an unconditional blob build would slow every ordinary jetson build and churn
the kernel's rebuild via the blob's refreshed mtime for nothing.

#### `./arroyo check` supplies it too — `ensure_user_blob` (2026-08-19)

`check` calls neither `kernel8` nor `esp-jetson`, and **two** `KERNEL_CFG_MATRIX` legs compile
`syscall.rs`: `arm-pi` (via `baremetal`) and the `arm-tegra-el0` leg below (via `tegra_el0`). So
`./arroyo check` in a `git worktree add`ed tree that had never built anything was already **RED on
`arm-pi`** with the same `couldn't read .../target/user_blob.bin`, independently of this arc —
measured at `f4454eff`: EXIT 1 after 4 m 27 s. An established tree hides it behind a blob left over
from some earlier `kernel8`, which is why it read as a recurring fresh-worktree papercut rather than a
standing bug.

`check_both` now calls `ensure_user_blob` before its first cargo invocation: present and non-empty ⇒
no-op, absent ⇒ one `build_user_blob` (measured 10.3 s cold, once per tree — 51-byte blob).
With the block in place the same fresh worktree runs **EXIT 0 in 4 m 28.9 s**: the whole gate got
*more* legs and stayed inside a second of the red baseline, because the old `arm-pi` failure aborted
that leg before it compiled anything. **Only-when-missing is
load-bearing**: `build_user_blob` re-objcopies the file on every run and `include_bytes!` registers it
as a rebuild dependency, so an unconditional call would recompile both aarch64 EL0 legs from scratch on
every `check`, for a file whose *contents* `check` never reads — `cargo check` neither links it nor
runs it. **A stub was rejected**: `UNAOS_TEGRA_EL0=1 ./arroyo esp-arm` (likewise `arm` / `test-arm`)
compiles `syscall.rs` and calls `build_user_blob` nowhere, so a fake blob left on disk would convert
today's loud build failure into a kernel whose EL0 payload is not a program — moving the failure from
the build to the bench.

### `arm-tegra-el0` — the leg that type-checks the armed Orin (2026-08-19)

Until this leg, **`tegra_el0` appeared in no `KERNEL_CFG_MATRIX` leg at all**, so the configuration
`UNAOS_TEGRA_EL0=1 ./arroyo esp-jetson` ships was type-checked nowhere; `UNAOS_TEGRA_EL0=1 ./arroyo
check` did not change that either, because the matrix legs deliberately ignore `$KERNEL_FEATURES`.
EXECGATE (`89967799`, reverted as `f4454eff`) is the proof: it widened three `#[cfg]`s in `shell.rs` to
`tegra_el0`, passed all 12 legs on both arches plus the pi/x86 byte-identity comparisons, and could not
compile the armed build. Re-applied against the new leg in a throwaway worktree, it reds it — and only
it — with the three errors nothing else sees:

```
error[E0433]: cannot find `boot` in `aarch64`        --> crates/kernel/src/shell.rs:4363:44
error[E0425]: cannot find function `run_program` ... --> crates/kernel/src/shell.rs:3459:32
error[E0425]: cannot find function `bg_program` ...  --> crates/kernel/src/shell.rs:4022:21
```

The widened `read_el0_image` still reads `arch::aarch64::boot::USER_REGION_SIZE` — `boot` is the Pi
slot module; the Orin's port is `mmu_tegra_el0` behind the `uslots` facade — and `run_program` /
`bg_program` are themselves still `any(all(baremetal, aarch64), x86_64)`, so the widened `run` and `bg`
arms went live in a build where their callees do not exist.

The leg is `arm-tegra`'s feature list verbatim **+ `tegra_el0`** — what the armed media build carries.
It is a **second** leg rather than `tegra_el0` appended to `arm-tegra` because `arm-tegra` is the only
leg anywhere that compiles the *shipped default* jetson image (`tegra` ON, `tegra_el0` OFF), a polarity
with real code behind it (`main.rs`'s `tegra_el0_start_maybe` stub under
`#[cfg(all(feature = "tegra", not(feature = "tegra_el0"), target_arch = "aarch64"))]`, the
`not(any(baremetal, tegra_el0))` arms in `sched.rs`/`exceptions.rs`); the all-off default leg does not
cover it, since all-off is `tegra` OFF too. Arming the one tegra leg would have traded the new hole for
that one. Side effect, deliberate: naming `tegra_el0` on an `arm-*` leg also removes it from the x86
mix universe (60 → 59 features, still 8 derived legs, pairwise coverage unaffected), where it had been
riding as an unclaimed "assume x86" knob and compiling nothing.

Cost: **8.3 s** the first time a tree compiles that feature set, **0.06 s** (cargo cache hit) every run
after — a fully warm `./arroyo check` with all 13 legs is 2.2 s end to end. Leg count 12 → 13;
`UNAOS_TEGRA=1 ./arroyo check` is green in 16.2 s.

### EL0-EL1CORE on metal (boot7f, 2026-08-25) — `bg` refuses fail-closed instead of killing the board

An EL0 task may only be dispatched from a core that is itself at EL1. On the Orin the boot core is
the only such core, and `sched.rs` measures that rather than assuming it. boot7f is the first flight
where the refusal was exercised from the shell.

| capture line | on the wire (quoted) | reading |
| --- | --- | --- |
| 11384 | `:: SCHED: [el0core] el1 core MEASURED: cpu=0 mask=0x1 (EL0-EL1CORE) ::` | one core stamped at EL1, `cpu 0`; the mask is measured, not a constant (`arch/aarch64/sched.rs:3209`) |
| 11492 | `:: tegra: JD2 — OUT \| bg: /fat/vug.elf: no core is at EL1 to host a background EL0 task on this platform (EL0-EL1CORE) ::` | the shell's own refusal text, on the panel and the wire |
| 11493 | `:: BGRUN: bg /fat/vug.elf — rejected (no core is at EL1 to host a background EL0 task on this platform (EL0-EL1CORE)) ::` | the scheduler-side record of the same rejection |
| 11407 | `:: SCHED: [el0core] rollup: el0refuse=0 el1cores=0x1 (EL0-EL1CORE) ::` | the rollup, printed before the `bg` attempt |

**The point of the row is what did NOT happen: the board stayed up.** `bg` previously took an EL0
task to a core that was not at EL1; the refusal above is the fail-closed replacement, and boot7f
continued to a live shell and 45 further `[orinclick]` census lines after it (`seq=4` at capture
line 11495 through `seq=48` at 11540).

**Foreground EL0 is unaffected, and boot7f shows it directly** — the boot's own EL0 round trip ran
to completion on the EL1 core: `:: TEGRA-EL0: el0-hello spawned at EL0 (boot core), verdict armed …`
(capture line 11396), `hello from EL0` (11410), `:: TEGRA-EL0: el0-hello round-trip -> PASS ::`
(11411). ⚠ The shell verb `run` was **not typed on boot7f** — only `bg` was — so "`run` is
unaffected" rests on the refusal's scope in `sched.rs` and on the `el0-hello` round trip above, not
on a captured `run` invocation.

**Reproduced on boot7h (2026-08-25, image `68c47585`), second flight, same shape:** `el1 core
MEASURED: cpu=0 mask=0x1` (capture line 14815), rollup `el0refuse=0 el1cores=0x1` (14844), the
typed `bg /fat/vug.elf` refused with the same paired lines (`JD2 — OUT | bg: …` 15004, `BGRUN …
rejected` 15005), and the board ran on for ~100 further minutes of census cadence. The fail-closed
refusal is now a two-flight result. (`run` remains untyped on both flights.)

### SMPINSTR on metal (boot7h, 2026-08-25) — the load witness prints its FIRST lines on Orin silicon

Before `a50358f0` the `:: SCHED: load ::` witness had never emitted a line on this board — its only
trigger sat behind `SCHED_ACTIVE`, which nothing on a tegra build sets (the full chain is in the
commit and in the spec's SMPINSTR block). boot7h is the first capture that carries it, and it
carries exactly two lines, which is the designed reading, not a shortfall:

| capture line | on the wire (quoted) | reading |
| --- | --- | --- |
| 14845 | `:: SCHED: load c0=--/f=never-folded c1=0%/f=3ms c2=0%/f=1ms c3=0%/f=2ms c4=0%/f=2ms c5=0%/f=3ms c6=--/f=never-folded c7=--/f=never-folded (ctx +0/win nofold=0x0) ::` | the unconditional BASELINE, before the drive loop. All 8 accounting slots print (`NUM_CPUS`, not the hard-coded `c0..c3` the arc removed); `c6`/`c7` are the surplus slots on a 6-core part and read `never-folded` honestly rather than being hidden |
| 14846 | `[pulse5] live c0=0ms c1=0ms c2=0ms c3=0ms c4=0ms c5=0ms c6=0ms c7=0ms span_max=0ms window=250ms folds=5` | the live-span line beside it — the staleness that used to be invisible, sampled at the witness |
| 14848 | `:: SCHED: load c0=100%/f=0ms c1=0%/f=0ms … (ctx +1/win nofold=0x0) ::` | one poll later: the boot core at 100% with a **zero fold age** — busy AND folding, i.e. the healthy reading the `!NOFOLD` tell exists to be distinguished from |

Then the lines stop, and their stopping is the measurement working as specified: the poll lives
inside `run_capstone_boot_core`'s drive loop, `jd2_console_pump` is dispatched and never returns,
so no further poll runs — "the poll is the loop, not an observer of it." No `!NOFOLD` printed
(no wedge was injected; that tell remains proven-present, never yet triggered). The spec now
carries `REQUIRE SCHED: load c0=(--|[0-9]+%)/f=` on the baseline's reachability argument (the
`[el0core] rollup:` precedent verbatim), go-red-proven against boot7g's slice, which predates the
arc and reds on exactly that row.

## JV1 — EL0 on the QEMU `virt` target (`UNAOS_VIRT_EL0`)

### Why: EL0 regressions were catchable only at a bench

`arch/aarch64/mod.rs` gates `syscall`, `bus` and the `uslots` facade on the **capability** feature
`aarch64_el0`, which nothing sets directly — it is implied by `baremetal` (Pi 4) and `tegra_el0`
(Orin). Both are board features for boards QEMU does not model: `baremetal` implies `pi`, and `pi` +
`tegra` is a hard `compile_error!` (`arch/aarch64/serial.rs:23`). The `virt` legs (`./arroyo test-arm`,
with or without `UNAOS_GICV3=1`) carry neither, so before this arc **`test-arm` exercised zero lines of
EL0 code** — measured, not assumed: `awk` over a plain `test-arm` capture returns no `el0`, `eret` or
`user mode` line at all. Every EL0/BSPRUN regression was therefore metal-owed, on hardware that stays
at the bench.

`virt_el0` is the third board term behind `aarch64_el0`, and the first one QEMU can run.

### The finding: `mmu_tegra_el0.rs` is board-NAMED, not board-COUPLED

The obvious reading of the gate is that the obstacle is the `#[cfg]` — add a term to it and the virt
kernel compiles the user machinery. That is false, and the measurement says so loudly: a build with
`aarch64_el0` on and no board term exits 101 on **329 errors, every one of them the `uslots` facade
resolving to nothing** (77 × `USER_SLOTS`, 50 × `USER_CODE_SIZE`, 29 × `slot_ttbr0`, …). The facade has
one arm per board and a bare capability selects none. The Cargo.toml comment on `aarch64_el0` had
already said this in prose — "arming the capability without a board to back it compiles code whose slot
backend does not exist."

So the arc's real question was where the third slot backend comes from. The parked brief budgeted a new
~900-line `boot_virt_user.rs`. It is not needed, and the reason is worth stating precisely because the
file's own name hides it:

* **`mmu_tegra_el0.rs` never names `mmu_tegra`'s `L1_EL1` static.** `install()` calls
  `live_ttbr0_root()` — a `mrs TTBR0_EL1` with the ASID stripped — and hangs the user window off
  *whatever EL1 root the boot path installed*. The module is regime-generic by construction.
* **`boot_virt::drop_to_el1` installs an L1 of exactly the shape `mmu_tegra` builds**: `L1[0]` = the
  low-1-GiB Device window (GICv3 distributor at `0x0800_0000`, GICR at `0x080A_0000`, PL011 at
  `0x0900_0000`), every RAM GiB a Normal-WB block, the rest invalid — same `TCR_EL1.T0SZ = 25`, same
  39-bit VA. So divergence (1) of the JETSON-EL0 section — *the user window cannot live in GiB 0, it
  goes in the otherwise-unused `USER_GIB = 480`* — holds on `virt` for the same reason, and `install`'s
  "verify the entry is invalid before claiming it" check passes on its own evidence.
* **The whole Tegra coupling is one predicate.** `carveout_overlaps` asks `mmu_tegra` for the
  SNOC-firewalled window set; `carveout_holes` is `#[cfg(feature = "tegra")]`, so it is cfg-split. QEMU
  `virt` has no SNOC firewall and no `/reserved-memory` carveouts, so the virt arm answers `false` on
  those grounds rather than as a stub. (Note the tegra arm would compute `false` there anyway:
  `carveout_holes` reads `HOLE_N`, which only the `tegra`-gated `resolve_carveout_holes` writes.)

`virt_el0 = ["aarch64_el0"]` therefore implies **neither** `tegra` nor `pi` — it drags in no board UART
and the virt PL011 stays the console.

### The trap this arc was standing in, and the leg that now guards it

Eleven `#[cfg]`s across five files carry a verbatim note: *"Cargo feature implication is ONE-WAY:
`baremetal`/`tegra_el0` imply `aarch64_el0`, not the reverse, so `not(aarch64_el0)` would diverge from
this predicate for anyone who enabled `aarch64_el0` ALONE. No gate leg builds that combination, which is
the trap — a byte-identity check over the legs would PASS while the hazard shipped."*

**JV1 is that combination.** Every negated site left longhand for that reason would have gone live
*alongside* its positive twin on a `virt_el0` build — duplicate definitions, not a silent hazard, but
only because someone wrote the longhand down. All 21 board-pair predicates
(`exceptions.rs` ×2, `sched.rs` ×5, `shell.rs` ×2, `video/quarry/live.rs` ×6, `video/dock.rs` ×5,
comments included) are widened line-neutrally to name `virt_el0`, and the new `arm-virt-el0` leg of
`KERNEL_CFG_MATRIX` is the leg those comments asked for by name — it is the only aarch64 leg with an
EL0 layer and neither `pi` nor `tegra`, so the family now fails independently of both boards.

Two things make the widening **complete** rather than merely careful:

* `arch/aarch64/mod.rs` now carries a `compile_error!` rejecting `aarch64_el0` with no board term. The
  configuration was never buildable (329 errors); saying so turns a documented drift risk into a
  diagnosable message.
* With that guard, the three board terms are exhaustive over `aarch64_el0`, so
  `not(any(baremetal, tegra_el0, virt_el0))` and `not(aarch64_el0)` are now **provably** the same
  predicate. Collapsing all 21 sites to the single-name spelling `aarch64_el0` exists for is therefore
  now safe — deliberately left as follow-on work, since it is a five-file edit with no behaviour in it.

### The bring-up and the witness

`main.rs::virt_el0_start_maybe()` is the `virt` twin of `tegra_el0_start_maybe`, the same five steps in
the same order: `mmu_tegra_el0::install()` → `syscall::setup()` → `syscall::protect()` →
`spawn_user("el0-hello", …)` pinned to the boot core → `spawn("virt-el0-verdict", …)`. It is folded onto
the `exceptions::install();` line in the JC3 GICv3 block, which is the only correct home: after
`boot_virt::drop_to_el1` (the user window hangs off the *live* `TTBR0_EL1`, which is not the EL1 root
until the drop), after `exceptions::install()` (that is what puts the real `VBAR_EL1` in place for the
`SVC`), and before `run_capstone_boot_core`, which never returns. Pre-staging onto the queue is the
supported shape rather than a workaround: `capstone_queue_pre_staged` exists precisely so the two
priority witnesses — which *drain* the queue — stand down when tasks are already staged.

The boot-core pin is load-bearing for one more reason than on the Orin: the JC2 `virt` secondaries are
still parked at EL2, so an EL0 task placed on one would hit `user_task_trampoline`'s `CurrentEL` guard
and be refused (EL0-EL1CORE).

### `EL1_CORE_MASK` — the one real defect, and the tree had already named it

The first armed boot installed the window, loaded the blob, passed the W^X AT probe — and then refused
to place the task:

```
:: SCHED: EL0 placement REFUSED (spawn) 'el0-hello' req=0 — no core at EL1 is a candidate ... n=1 ::
:: SCHED: [el0core] rollup: el0refuse=1 el1cores=0x0 (EL0-EL1CORE) ::
```

`spawn_user` filters placement through `EL1_CORE_MASK`, which a core writes **only** by measuring its own
`CurrentEL` in `sched::mark_el1_core()`. `boot_tegra` stamps on the JM6 drop; `boot_virt` never has — and
`sched.rs`'s own comment said exactly that: *"drops to EL1 through `boot_virt` (not this arc's lane, so it
stamps nothing)"*. So the EL0-EL1CORE guard was doing its job perfectly: on virt, no core had ever
**proved** it was at EL1, and the guard fails closed.

The fix is one folded, line-neutral statement at the tegra site verbatim — after `percpu::init(0)` (the
stamp needs `cpu_index`, and TPIDR_EL1 is RESET-UNKNOWN on this core until that re-seed) and above
`virt_el0_start_maybe()` (an unstamped mask refuses the pinned spawn). It is **gated `virt_el0`, not
unconditional**: on a knob-off virt boot the stamp would flip the `[el0core]` rollup from `el1cores=0x0`
to `0x1` with no EL0 spawn path in the build to justify it, changing a line in a run this arc must leave
byte-identical.

With the stamp, the same boot reads:

```
:: SCHED: [el0core] el1 core MEASURED: cpu=0 mask=0x1 (EL0-EL1CORE) ::
:: VIRT-EL0: user window installed — VA 0x7800000000 (L1_EL1[480]), backing PA 0x40017000, 8 slots ::
:: M6c: user blob loaded (51 bytes) ::
:: M6b: user code page EL0-RX/EL1-RO (AT probe: EL0-read OK, EL1-write denied) ::
:: VIRT-EL0: el0-hello spawned at EL0 (boot core), verdict armed — entry 0x7800000000 sp 0x7800004000 ::
:: SCHED: [el0core] rollup: el0refuse=0 el1cores=0x1 (EL0-EL1CORE) ::
:: VIRT-EL0: el0-hello round-trip -> PASS ::
```

with `CAPSTONE COMPLETE — all 6 sync primitives verified in one boot` and both SMP heartbeat PASSes
still on the same boot.

**The witness tag.** `install()`'s six witnesses were hard-coded `TEGRA-EL0:`, so the first PASS boot
printed `:: TEGRA-EL0: user window installed ::` **on QEMU virt** — naming a board absent from the build.
They now route through an `EL0TAG` const: `"TEGRA-EL0"` under `tegra_el0`, so every existing Orin
capture, spec and `awk` pattern matches the identical string, and `"VIRT-EL0"` under `virt_el0`.

**Cooperative, exactly as JC3 leaves things.** The drop disables the physical timer, `SCHED_ACTIVE`
stays false, and the shared `__vec_irq` stub still banks EL2 state (`irq_el!()` == `"2"`), so there is
no IRQ source and the EL0 task runs to its next `svc`. **EL1 timer preemption on virt is a separate
arc** — it needs an EL1-non-banking `__vec_irq`, and nothing here touches `irq_el!()`.

Run it with:

```
UNAOS_GICV3=1 UNAOS_VIRT_EL0=1 ./arroyo test-arm 60
```

Witnesses on the wire — `VIRT-EL0`, never `TEGRA-EL0`, because `test-arm` captures and Orin metal
captures are read by the same eyes and the same `awk` patterns, and a `TEGRA-EL0` line emitted by a QEMU
`virt` boot would be an actively misleading artifact:

```
:: VIRT-EL0: el0-hello spawned at EL0 (boot core), verdict armed — entry 0x... sp 0x...
:: VIRT-EL0: el0-hello round-trip -> PASS ::
```

`virt_el0_verdict` is a tail-defined twin of `tegra_el0_verdict` with the same four-counter assertion
(`exited_ok == 1`, everything else 0) and the same CNTPCT bound, so a wedged EL0 task reports FAIL with
its counts instead of hanging the boot dark. It is a twin rather than a widened `#[cfg]` so that the
Orin's live, metal-flown path keeps this arc's fingerprints off it entirely.

### Non-regression

`virt_el0` default OFF ⇒ `mmu_tegra_el0` is not compiled on `virt`, `uslots` has no virt arm, the folded
`virt_el0_start_maybe()` call emits zero instructions (`#[inline(always)]` empty body), and all 21
widened predicates read exactly as they did. Every new source line is either `virt_el0`-gated or at a
file tail, per this tree's standing `panic::Location` rule — `syscall.rs` and `main.rs` compile into the
knob-off Pi `kernel8.img`, and a line inserted above an existing `panic!`/`assert!`/bounds-check site
shifts its baked `Location` and moves the image hash.


## DARKWIN-GUARD — the 2026-08-18 trunk-merge boot hang, and the dark-window serial latch

### The failure

The first hw-jetson base carrying the month of trunk desktop/userspace work (merge `ceaa32b8`,
tip `b86f6c33`) never booted the Orin: ~10 attended boots, none past the NVIDIA logo, while the
pre-merge base `92997297` booted the same board completely minutes apart. A pre-EBS banner build
proved the loader reached `ExitBootServices`; the kernel's first serial line (`:: tegra: mmu live`,
emitted by `tegra_early_stop` in `main.rs` immediately after `mmu_tegra::init` returns —
`mmu_tegra::init` itself contains no print) never appeared. Peter confirmed the board never reset —
a hang, not an exception→reset. hw-pi4 booted the identical trunk content on Pi silicon, so shared
aarch64 code was exonerated wholesale.

### The root cause (found by reading the window's own diff — zero boots)

The merge added `kernel_main` step 0a2 — EDID-CARRY's `video::init_edid`, **unconditional on every
arch and every build** — which emits its witness line via `serial_println!` *before* step 0b's
`tegra_early_stop`. On tegra that write polls UARTC's LSR at `0x0C28_0014` while the kernel still
runs under the UEFI-handoff translation tables, which map RAM but **not** the Tegra device window
(JM2 R4: the kernel faulted on its first UARTC read — the fact that created `tegra_early_stop`'s
"install the MMU FIRST — SILENT" ordering in the first place). Per the R4 record in `mmu_tegra.rs`,
that fault lands in UEFI's still-resident ArmCpuDxe vectors — but after `ExitBootServices` their
reporting path is gone, so the observed outcome on the box is a silent stop at the logo either way.
`mmu_tegra.rs` itself was untouched by the merge — the kernel died *upstream* of it, on a new
caller the merge placed in the dark window. The Pi is immune because its bare-metal path runs
`mmu_init` before `kernel_main`; x86 is immune because its serial is ISA port I/O (`0x3F8`), which
no translation table gates.

### The fix: kill the class, not the caller (`ed8f810c`)

A **dark-window latch** in `arch/aarch64/serial.rs`'s `cfg(tegra)` UART mod: every byte offered
before `mark_mmio_ready()` is dropped and counted, never written. `tegra_early_stop` arms the latch
on the line after `mmu_tegra::init` returns, then witnesses the count
(`:: tegra: dark-window guard — N byte(s) dropped pre-map ::`) and re-emits the EDID witness the
window ate, so the reading still reaches the wire. Nonzero N is a *reported* fact that some caller
printed pre-map — the UARTC class can no longer hang the board, only announce itself. The witness
is byte-granular by design: a future pre-map caller's *content* is still lost from the wire (the
fbcon and selftest mirrors carry it), the count is what survives. Scope caveat: the latch guards
UARTC only. `fbcon`'s framebuffer writes in the same window (step 0's `fill_screen`, and — post-
guard — the mirrored text of any pre-map print) touch the GOP surface, which UEFI's own tables map;
on the bench board the firmware hands over no linear framebuffer, so fbcon is inert there. Non-
tegra builds are byte-identical: everything sits inside `cfg(feature = "tegra")` in tail-defined
blocks with same-line calls, and `4f2f1229` proves it (bare `kernel8` at baseline vs the fixed
tree: bit-identical, `cmp` clean — the first cut `ed8f810c` had broken this via panic-`Location`
line shifts).

The alternative — gating `init_edid`'s call site on `not(tegra)` — was rejected because it fixes
one caller: any future unconditional early print (and the merge added its by design, for witness
coverage on every arch) would re-introduce the identical silent hang. The latch converts the
UARTC class from "undebuggable dark-window death" to "counted, witnessed, harmless".

### Verification status

Zero-boot: `UNAOS_TEGRA=1 ./arroyo check` green both arches (+12 cfg legs); `./arroyo test-arm`
clean; media validated (`strings`: 130 `tegra:` lines, the guard's own witness string present —
the validity rule's proof-the-instrument-exists check). Metal: **pending** — boot 2
(`boot2-darkguard-ed8f810`, staged with boot 1's exact knob set so the guard is the only delta)
owes the verdict: `dark-window guard — N` with N > 0, the re-emitted EDID line, then the full
pre-merge JD/JB chain to the JD2 shell. If boot 2 still hangs, the conviction is incomplete and
the standing fallback is the M1 stack-switch-at-entry instrument (rmbp 0's design, deliberately
unbuilt so each boot carries one variable).

### Metal verdict (boots 2–3, 2026-08-18/19) and the second bug: SVCVEC

Boot 2 (`boot2-darkguard-ed8f810`) confirmed the conviction on silicon: the guard counted **55 and
89 dropped pre-map bytes** across two power-cycles (`:: tegra: dark-window guard — N byte(s)
dropped pre-map ::`), the EDID witness re-emitted (1920x1200), and the boot ran JB2b HID, 5/5
secondaries via PSCI, and RAST at 30.3 fps — everything the pre-merge base could do and more.
(A CAPSTONE 6/6 block in the recovered scrollback was initially misread as this boot's; it is
QEMU/virt content from earlier in the shared capture — `workers on cores 2 + 3` is the `start_aps`
signature, and the tegra terminus pins `CAP_CORES = [0, 0]`. See the CAPSTONE-unreachable note
below.) It then froze on a second, unrelated merge-era defect: el0-hello's first `svc #0` landed
in the halting fault logger (`ESR=0x56000000 EC=0x15 ELR=0x7800000014`), because JETSON-EL0 (M1b)
had widened `syscall.rs`/`bus.rs` to `any(baremetal, tegra_el0)` but left the 0x400 vector's
`svc_vec!`/`svc_stub!`/`aarch64_el0_fault_handler` gated on `baremetal` alone — a live EL0 spawn
path with no syscall dispatch. **SVCVEC** (`33f94623`) widened the four cfg lines in place.

Boot 3 (`boot3-svcvec-33f9462`) closed the arc: `:: SVC: EC=0x15 nr=1 — EL0->EL1 syscall path
live ::`, `hello from EL0`, `:: TEGRA-EL0: el0-hello round-trip -> PASS ::` — the first EL0
round-trip on Orin silicon — then the JD2 interactive shell (the arc gate), JD4 console-owns-panel,
JD20 pointer, and a live interactive GUI session. Spec `jetson-sync1.spec` promoted the el0-hello
line PENDING→REQUIRE (`1f0c3aff`). Still open: TEGRA-SD identify (honest stop at M2, `card
detected / no identified card` — the block-publish witness stays PENDING) and `CAPSTONE COMPLETE`,
a PENDING spec line whose analysis shows it is **structurally unreachable on the tegra path as coded** (not flaky, not
starved): `run_capstone_boot_core`'s `priority_aging_witness` calls `run_until_empty`, whose
drained-queue precondition is false on tegra — the JD2 console pump (infinite, cooperatively
yielding, spawned pre-drop) and the el0 tasks are already staged, so the drain never returns and
the `spawn("capstone", …)` after the witness block is never reached. Header-without-verdict in
both boots' captures confirms it. Fix owed (skip drain-witnesses on a non-empty entry queue +
hoist the capstone spawn — `sched.rs`, shared kernel-core, negotiation required); the spec line is
demoted to PENDING until it lands. Lossy-TCU caveat, re-proven: boot 3's capture lost the guard and
EDID head lines entirely — single-print witnesses need the boot-2 cross-capture evidence or 24–32×
repetition.

### SDID — the identify ladder gets evidence (boot-4 owed)

Boot 3's `recon done at M2 (no identified card / honest stop)` was an evidence-free failure: every
identify rung was `.ok()?`, so the ladder died silently somewhere past card-detect. SDID
(`ecef8086`, hardened per delta review) makes failure impossible to hide: `send_command` returns
the INTERRUPT register at the failing rung; `cmd_step` names every command and on failure prints
INTERRUPT/PresentState/CONTROL0/1 then resets CMD/DAT so the controller is not left inhibited;
SD-spec settle delays (power/clock/CMD0/ACMD41 rounds); the Tegra vendor block (tap/trim, comp pad,
auto-cal config) is snapshotted before `SRST_ALL` and the firmware's own values restored after —
per-register poison guard: a poisoned word is left at reset defaults, never authored; pre-reset
Host Control 2 is printed with 1.8 V-signalling decoded (surfaced, not worked around); CMD8 timeout
is treated as an SD v1.x card (ACMD41 drops HCS), not as fatal. Read-only scope, stated precisely:
the recon path cannot reach a write; the file's write path (CMD24/25) is pre-existing
ORIN-SDMMC-2/INSTALL-1 work, double-gated behind `sdmmc_arm`/`install_target`, absent from the
recon build — the old "no write command exists in this file" header claim was stale and has been
corrected in place. Boot 4 either publishes the block backend or names the dying rung.

### Boots 4e/4f (2026-08-21) — SDID's answer arrives as an SError, and the first CAPSTONE on Orin

**Boot 4e** (`cc82df76`, knobs TEGRA+TEGRA_EL0+RAST+SDMMC): the SDID ladder's first metal flight
ended in `Unhandled Exception in EL3` — an SError (`esr_el3=0xbe000011`, EC=0x2f async external
abort) taken from kernel EL2 code (`elr_el3=0x25b153548`, `spsr_el3` M[3:0]=EL2h). The last
witness on the wire is `M2: pre-reset Host Control 2 = 0x3400`; the fault raised at the rung after
it (the SRST/clock touch). SDID's named-rung design could not name it because the abort is
asynchronous and trapped to EL3, above every witness. Boot 3's pre-SDID code never reached this
rung (it stopped at `no identified card` before the reset). Everything before SDMMC was green
(bootloader, MMU, XCARVE-6, panel LIVE, JB1/BPMP, HEAP-GUARD); nothing after it ran. The
block-publish spec line stays PENDING; the next SDID step must make the reset-rung access safe
(clock/power state proven before the touch) rather than better-witnessed. Full dump in
`capture/line-acm0/raw.log` past byte 2274859.

**Boot 4f** (same tip, SDMMC omitted — the isolation control): with the fatal rung compiled out,
the boot ran end to end, convicting the SDMMC path (the reset rung after M2 is the leading suspect; the abort is asynchronous, so an earlier SDMMC access cannot be fully excluded). Verdicts, all content-anchored in
this boot's window (`capture/orin2-boot4f.log`):

- **`CAPSTONE COMPLETE` printed for the first time on the post-merge trunk scheduler** (pre-merge
  kernels completed CAPSTONE on this board 2026-07-08 and 2026-07-18, same tegra signature; the
  post-merge scheduler's pre-staged JD2 queue made the spawn unreachable until CAPSTONE-GATE) —
  all 6 primitives PASS, tegra
  signature confirmed (`workers on cores 0 + 0`, the `CAP_CORES=[0,0]` pin — not the virt
  scrollback signature). The CAPSTONE-GATE witness fired exactly as designed:
  `drain witnesses SKIPPED (queue not drained at entry — 3 task(s) pre-staged)`. Spec line
  promoted PENDING → REQUIRE; replay vs this capture: **MBENCH PASS 11/11 REQUIRE, 0 FORBID**.
- **RAST-MC on metal**: 5 secondary cores online and dispatching, pipeline width 5 (render cores
  1–5, present on core 0), 1-core baseline 90 frames / 680 ms = 132.4 fps, 3000 KiB buffers off
  the 48 MiB heap.
- **el0-hello round-trip PASS** re-proven on this tip (SVC EC=0x15 nr=1 live).
- **DARKWIN guard: 89 byte(s) dropped pre-map** — same magnitude as boot 2's second cycle.
- **JB11 armed census** ran (BAR2 IOCTL_CFGTBL_READ path, no xHCI operational register written).
  The suppressed control boot (`UNAOS_NOJB11=1` rebuild) is still owed for the XCARVE pair.
- **IRQEL-RT EL1 live-arm: still unproven on metal.** The only `timer LIVE: IRQ delivery
  confirmed` witness precedes the JM6 EL2→EL1 drop (capture lines 1013 vs 1437), so it is the EL2
  arm again; no interrupt was taken at EL1 this boot. The EL1 half remains compile-proven only.

---

## ONECARD-PI — the Pi is a one-card OS (audit + the two changes it produced)

Peter, 2026-08-13: *"x86 no longer needs the data card so Pi should not either. UnaOS should be
loading like a normal OS on the one card with a unafs partition and everything."*

The x86 side reached that state by flipping a default (`sdhcblk` on by default, 19a56662) and then
teaching `program_source` to prefer the boot volume's serial over handle order (591bf6e6), because on
that machine a USB stick inserted merely to CARRY files could claim the global slot and silently
become the program source. This arc asked whether the Pi had the same disease. **It did not** — the
Pi's structure already forbids it — so what this arc landed is one piece of evidence and one cost
removal, not a port of the x86 fix.

### The audit: where a USB volume could have crept into the Pi's load path, and why it does not

| Path | What it binds | Can USB win? |
|---|---|---|
| `block::program_source()` | aarch64 takes the `not(all(x86_64, sdhcblk))` arm — a **one-rung** ladder, the global `BLOCK_DEVICE` | No. `BlockHandle::Usb` is not in the ladder on any arch (`fs/fat.rs` says so verbatim: "`program_source` never returns it") |
| The global `BLOCK_DEVICE` itself | `register_sd` (from `emmc2::finish`) publishes the card and flips `BACKEND` to `BACKEND_SD`, synchronously on the BSP, long before xHCI enumerates | No. The aarch64 `publish_usb_geometry` claims the global **only while** `BACKEND != BACKEND_SD`; a stick stays reachable under `USB_BLOCK_DEVICE` and nowhere else (PI-FS-2) |
| `run` / `bg` | `shell::vfs_path` → `vfs_mount_table()` → `MountTable::resolve`'s longest-prefix rule | No. `/fat` binds `BlockSource::Default` (the card); `/usb` is mounted **only if a stick is present**, and a `/usb/...` path with none present fails `-ENODEV` rather than falling through |
| ELF1 / EXEC1 / K2 | `fs::fat::mount()` = `BlockSource::Default` | No |
| K3 / K4 | `unafs::locate()` + `block::read_block` / `write_block`, with the sector COUNT taken from `emmc2::card_num_blocks()` rather than the global — deliberately, so a small USB reader cannot bound the span | No |
| K2-ACL volume binding | `AtrBinding { BS_VolID, count_of_clusters }` from `FatFs::volume_fingerprint()` on a `Default` mount | No |
| `install::selfguard` boot-device guard | keyed on `BOOT_SERIAL`, which aarch64 publishes as **0** (the Pi does not boot through the UEFI loader) — the guard prints DISARMED | n/a |
| `wifi::firmware` (the one sanctioned USB-preferring read, via `alternate_program_source`) | x86-gated at every `main.rs` call site | Not on the Pi |

**The `sdw` read-only gate does not apply here.** `sdw` and `sdhcblk` are `target_arch = "x86_64"`
throughout `drivers/block.rs`, and `arroyo` strips `sdw` from every aarch64 feature list so the media
hash does not shift. What keeps the Pi honest is a different mechanism with the same shape: USBFALL
F1's `guard_default_write_backend`, which fails a `Default` write **closed** (`NotReady`, one witness
line) on a build whose canonical backend is SD but where no SD registered — rather than letting the
write land on somebody's stick.

The `storm [n] fat` writer still targets USB (`BlockSource::Usb`, raw-scratch fallback). That is
correct: it is an operator-typed provocation for the USB-storage campaign, it is not on any boot
path, and with no stick attached it exits immediately with
`:: STORM: fatw done leg=none — no USB block device enumerated; nothing exercised ::`.

### M1 — `ONECARD`: the boot medium names itself

The audit's finding was that the Pi's one-card property was true but **unwitnessed**. A capture
proved it only by the ABSENCE of USB lines, which is the same inference `sdhc.md` §12.4 records as
falsified on the x86 side. `drivers::emmc2::onecard_witness()` (called from the aarch64 bare-metal
boot sequence immediately after `emmc2::probe()`) prints one line carrying the four fields that make
the claim falsifiable:

```
:: ONECARD: boot medium = SD backend, N blocks (M MiB) | p1 program volume FAT32 'UNAOS-PI'
   vol_id=0x… | p2 native volume base_lba=… blocks=… | usb=absent — no second medium was
   consulted to reach this point ::
```

Unconditional, not behind `witness`: "UnaOS boots and runs from a single card" is a property of a
DEFAULT boot, so a default boot is the capture that must carry the evidence. Reads only — one FAT
mount and one MBR walk, both of which the boot performs moments later anyway. Deliberately **not**
shaped like a fixture verdict (no `-> PASS ::` tail) so it stays outside `pi4-regression.spec`'s
`COUNT 25` fixture census: it describes the medium, it is not a twenty-sixth thing that can pass.

`usb=absent` is scoped honestly — at that point in the boot xHCI has not enumerated, so the field is
a statement about the boot SEQUENCE (nothing USB was needed to get this far), not a promise that no
stick will ever appear.

### M2 — the EMPTY-PORTS exit: a one-card boot stops paying for an empty bus

`piusb::enumerate()`'s pump had three exits — storage-ready, keyboard-armed + 6 s settle, and the
30 s backstop — and *nothing is plugged in* reached only the last of them. A Pi that needs no USB
medium to boot is exactly the machine that arrives there with every port empty, so the one-card
layout was, in effect, billed 30 s of boot for re-reading five PORTSC words that had read `CCS=0
CSC=0` since power-on.

The exit added by this arc is keyed on the SAME evidence `PortscWitness::verdict` already uses for
its `NO-CCS-EVER` branch (`saw_ccs` / `saw_csc`, accumulated from raw PORTSC reads), so it can claim
nothing the verdict would not, and it sets no `enum_advanced` — an empty bus is not an advance, and
the verdict stays free to print `NO-CCS-EVER` after the loop. Three conditions, each a reason:

* `have_baseline` — the start sample landed, so the bitmasks mean something.
* `poison.is_none()` — a non-decoding BAR reads `0xffffffff` and `sample()` refuses to decode it, so
  CCS would be unset for a window that is **dark** rather than **empty**. That is the one state in
  which silence is not evidence, and it keeps the full backstop.
* `saw_ccs == 0 && saw_csc == 0` at every sample within `PIUSB43_NO_DEVICE_EXIT_S` (8 s, several
  points at the 2 s cadence — the decision rests on a series, not one read).

Why 8 s is *safe* and not merely short: CCS is an **electrical** property of the port, asserted after
connect debounce (~100–200 ms once PP is up), not a product of enumeration. A device slow to
ENUMERATE — a hub, a stick behind a hub, a device needing several address attempts — still asserts
CCS on the ROOT port it is wired to within that debounce, and this exit reads root ports only. So an
exit here means nothing is electrically attached to any root port, which no further waiting changes.
A boot with a keyboard or stick attached never reaches the branch (`saw_ccs` is set at the first
sample that sees the connect) and pays exactly what it paid before.

The exit prints the window it releases, and `PIUSB43_PUMP_BACKSTOP_S` was named for that reason — a
literal `30` in two places is how such a report drifts away from the deadline it describes.

### Verification status

`piusb.rs` compiles only under `feature = "piusb"` (`UNAOS_PIUSB=1`), which the default `kernel8`
image does not carry, so M2 is **byte-identical off the knob** and the `kernel8-test` battery does
not exercise it. Nor can QEMU: `raspi4b` models no PCIe RC, so `enumerate()` returns at the READY
gate before the pump. M2 is type-checked on the `arm-pi` cfg leg (which carries `piusb`) and its
behavioural proof is a **bench item** — a `UNAOS_PIUSB=1` metal boot with nothing in the USB ports
should print the `EMPTY-PORTS exit at 8s` line and reach the shell ~22 s earlier than before.

M1 is on the default path and is proven in QEMU by the gate below.

## ORIN-WM1 — the Orin's first real `wm` window on the inherited scanout (`UNAOS_ORINDESK`)

The first rung of the Orin desktop ladder: **one** compositor window, minted and composited onto the
JD1 inherited scanout. Default OFF, one cargo feature (`orindesk`), one knob (`UNAOS_ORINDESK=1`).

### Why it is a small change

`video/mod.rs` declares `pub mod wm;` **unconditionally**, so the ~20k-line window manager and
compositor has been compiling into the jetson image since the module existed, and `tegra_early_stop`
already calls `wm::retile_on_ready()` at the JD1/JD2 seam — `wm` is linked *and reached* on this board
today. Its table is simply empty. Everything this rung calls (`reserve_stage`, `spawn_geometry`,
`create_at`, `present_outcome`, `composite`) is an ungated `pub fn`; **no file under `video/` is
touched**, and the `pidesk`-gated arms inside `wm` (dock, strip, crystal, the panel-wide `DESKTOP_BG`
clear) stay off, because `orindesk` is a different feature. No furniture is armed.

### The one real gap it closed

`wm::reserve_stage` — which sizes the compositor's staging buffer — has exactly one caller in the
tree: `video::init_panel`. **The Orin never calls it.** This board seeds `video::WRITER` directly, in
`tegra_early_stop`'s JD1 block, so the staging buffer was never allocated here and every composite
would have fallen back to lazy growth (`try_reserve` inside a present's IRQ mask — the WEDGE-12 shape
that site exists to prevent).

`reserve_stage` grows a `Vec`, so it must run **after the heap**. On the tegra path that is *not*
`kernel_main`'s `memory::init`: `tegra_early_stop` is `-> !` and diverges before `kernel_main` ever
reaches that line. The call therefore rides `tegra_early_stop`'s **own** step 3c heap line,
`:: KERNEL HEAP ALLOCATED ::`, which is the first instruction on this board where all four of
`reserve_stage`'s preconditions hold at once:

| precondition | satisfied by | position |
| --- | --- | --- |
| panel geometry known | the JD1 `WRITER` seed | ~170 lines above |
| heap live | `memory::init` (step 3c) | 2 lines above |
| IRQs live | JM4 `exceptions::enable_irq` | ~15 lines above |
| no composite pass in flight | boot core alone, scheduler not started | — |

`live_core_count()` is 1 on tegra (the build carries `tegra`, not `baremetal`), so entry 0 alone is
sized; `stage_worst_case` caps at `MAX_STAGE_BYTES` = 4 MiB against the 48 MiB aarch64 heap.

### Why not `jd2_console_pump`

It is the other live tegra seam, and it is the wrong one for this rung. `jd2_console_pump` is a
`sched::spawn`ed task on a `TASK_STACK_SIZE` stack, and `composite_inner`'s aarch64 stack cost is
already on the ledger (occ62 records stack exhaustion as the reason that function was reshaped) — the
Pi has twice overflowed a 16 KiB kernel stack in the desktop-arming cascade, a failure that does **not**
reproduce on the QEMU gate. `tegra_early_stop` runs on the boot stack. The rung that hands the panel
to a desktop has to answer the stack question; this one declines to ask it.

### What lands on glass

`wm` paints no panel-wide backdrop on this build (the whole-panel `DESKTOP_BG` clear is `pidesk`-gated
on aarch64 — `wcf.rs` reports it as `NOCLEAR`), so the composite writes the window's box and nothing
else: the JD1 boot log keeps the rest of the panel. The staged blit `flush_rect`s what it wrote, which
is what makes the pixels visible to a DCE that scans the carveout from DRAM and does not snoop.

The surface is a heap-backed `Bgr`/4-byte `FrameBuffer` — a statement about `wm`, not about the panel:
`wm::draw_window` reads each source pixel as the little-endian word `0x00RRGGBB`, and the compositor
converts into whatever the panel actually is when it blits. Content is four quadrants (red / green /
blue field / yellow) with a magenta centre block and a white 4 px frame, in the `0x00RRGGBB`
convention `jd1_test_pattern` uses, so a swapped red/blue would name a conversion defect rather than
hide one.

### Witness

One line, on the wire, from `orin_wm1`:

```
[orinwm1] win=1 panel=1920x1200 surf=640x400 box=650x444 at (635,378) scale=1 stage=4194304 present=Composited -> COMPOSITED
```

The trailing verdict is DERIVED from `present_outcome`, not asserted: a present that came back
`Suppressed` or `NoRow` prints `-> PRESENT-DECLINED` instead, so the line a bench capture is counted
from cannot claim a composite that did not happen.

Every decline is named on the same `[orinwm1]` tag and none is fatal to the boot —
`reason=no-panel` (headless: no JD1 scanout), `reason=alloc`, `reason=geometry-unavailable`,
`reason=create-failed`, `reason=extent-overflow`, `reason=empty-extent`.

### ORIN-CHROME — the window's frame, and the read-back that proves it reached glass

**The chrome painter was never gated off on this board, and boot7f proves it.** The orin-5 baton
recorded "the window has NO FRAME … `chrome_raster`, `CHROME_CELL`, `caption` are all 0 symbols in
the flown ELF, dead-stripped". All three are compile-time constructs — `chrome_raster` is a
`const fn` in `video/font.rs` consumed only by `const CHROME_SIZE`, `CHROME_CELL_W`/`_H` are the
`pub const`s it feeds, and the caption's painter is `wm::draw_title`, not `caption`. Const-evaluated
constants leave no runtime symbol whether or not the chrome paints, so that check could not have
come out any other way.

The positive evidence is in the same capture, three lines above `[orinwm1]`:

```
[crispy] theme=us-crispy-modern@0787ba9f frame=5 bevel=1 title_h=34 radius=12 ctrl=24 gap=12 face=0xececee …
[ceramic] derived=peter-2026-08-09 algo=brushed-1d …
[knurl]   derived=peter-2026-08-09 algo=crosshatch-2x45 …
```

`wm::crispy_witness` has exactly one caller — `paint_window`'s `if !r.compat` chrome arm — and is
latched once per boot, so its presence proves a window was framed rather than that the constants
exist. `paint_window` itself carries **no `#[cfg]` at all**: the `wc` / `pidesk` gates in
`composite_pass_half` and `composite_inner` cover *furniture* (`strip::compose_all`, the
dock/crystal sprite arming), never window chrome. Reachability on the armed jetson build is a `bl`
chain, not an inference: `orin_wm1` → `wm::composite` → `wm::paint_window` → `wm::draw_title`.

**What the wire could NOT say** is whether those pixels reached the scanout. `[crispy]` proves the
painter ran; this panel is a DRAM carveout scanned out by a block that does not snoop, so the
compose's trailing `flush_rect` is a real step that can fail on its own. `orin_chrome_probe` closes
that with a ground-truth read-back through `FrameBuffer::read_pixel` (the compositor's own verify
primitive — bounds-checked, `None` off-panel), nine reads, once, on the boot core:

```
[orinchrome] probe=kl_top at (960,378) got=0x00b4b4b9 want=0x00b4b4b9 -> MATCH
…
[orinchrome] win=1 box=650x444 at (635,378) frame=6/6 content=0x00ff00ff@(960,600) MATCH strip=… face=… ctrl=… -> CHROME-ON-GLASS
```

Six probes carry an EXACT verdict and only six can: `paint_window` machines the window face, the
title strip and the control discs through `video::ceramic` (and the discs additionally through
`video::knurl`), so none of those pixels equals a theme constant. The keyline and the two bevel
hairlines are documented in that same function as deliberately **not** machined, so they are
`theme::FRAME_LINE`, `theme::BEVEL_LIGHT` and `theme::BEVEL_SHADOW` exactly — sampled at the box's
mid-edge, which clears `theme::CORNER_RADIUS` at both ends by construction. The ceramic population
(`strip=`, `face=`, `ctrl=`) is printed **raw and unjudged**, for comparison against `[crispy]`'s own
`face=` / `title_act=` fields.

The **content probe is the discriminator**: the surface's magenta centre reaches the panel at
`scale = 1` through the same compose and the same `flush_rect` as the frame. Frame probes all
missing *with* the content probe hitting is `CHROME-MISSING` — chrome specifically did not land.
Both missing is `COMPOSITE-NOT-ON-GLASS` and the frame is not the story. The verdict is DERIVED from
the hit counts, never asserted, on `[orinwm1]`'s own rule.

### Gating and verification status

`orindesk` is standalone (it does **not** imply `tegra`, mirroring `smpmark`), but every one of its
sites is inside a `tegra`-gated module (`arch/aarch64/display_tegra.rs`) or a `tegra`-gated block
(`tegra_early_stop`), so `UNAOS_ORINDESK=1` alone compiles nothing. Arm it as
`UNAOS_TEGRA=1 UNAOS_ORINDESK=1 ./arroyo check`, or `UNAOS_ORINDESK=1 ./arroyo esp-jetson` (which
forces `tegra`).

The ARMED polarity is type-checked by the **`arm-tegra-orindesk`** leg of `KERNEL_CFG_MATRIX` —
`arm-tegra`'s list verbatim plus `orindesk`, added because no leg anywhere carried `tegra` together
with the desktop family, i.e. the armed configuration was compiled by nothing (the
`tegra_el0` / `simmer_test` / `xusbfw` / `smpmark` shape). Board legs 8 → 9, mix legs unchanged at 8,
total cfg legs **16 → 17**.

QEMU models no Tegra234, so the behavioural verdict is **metal-owed**: an attended Orin boot with a
DisplayPort monitor should show one bordered window with a title bar, centred on the panel, over a
still-readable boot log, and the `[orinwm1] ... -> COMPOSITED` line in the serial capture.

Default OFF is **measured, not argued**: the `main.rs` edit is a statement appended to an existing
line, so no line moves in any file compiled knob-off outside `display_tegra.rs` itself, and that file
is `tegra`-gated in full (neither the Pi nor x86 compiles a byte of it). ORIN-CHROME inserts its
probe *inside* `display_tegra.rs`, which does shift panic `Location` line numbers later in that one
file — so the claim is made on the artefact rather than on the edit shape: `esp-jetson` built
knob-off either side of the change yields a **byte-identical objcopy'd loadable image**
(`llvm-objcopy -O binary kernel.elf`, sha256 `d16934db6713…`). The staged `kernel.elf` itself is
*not* compared — it carries build-path and debug metadata — and neither is the ESP, which embeds
`SRC.TGZ` and is a guaranteed false positive.

### FLOWN 2026-08-25 (boot7f) — the witness line printed on metal

The wire half of the metal debt above is discharged. Serial capture
`~/unaos-bench/capture/line-acm0/orin.log`; boot7f's kernel banner is at capture line 11091 and the
run's tail is line 11540. At **capture line 11110**:

```
[orinwm1] win=1 panel=1920x1200 surf=640x400 box=650x444 at (635,378) scale=1 stage=4194304 present=Composited -> COMPOSITED
```

**This is the first composited window on the Orin.** Three things the line settles:

* **The staging buffer is allocated on this path.** `stage=4194304` is `MAX_STAGE_BYTES` (4 MiB) —
  the `reserve_stage` gap this rung was written to close, now measured rather than inferred.
* **The present was a real composite.** `present=Composited` is `present_outcome`'s own return and
  the trailing verdict is derived from it, so `-> COMPOSITED` cannot have printed over a
  `Suppressed` or a `NoRow`.
* **The box carries the full chrome geometry.** 640x400 of surface becomes a 650x444 box: `+2 x
  BORDER` horizontally and `+ TITLE_H + 2 x BORDER` vertically, against `video/theme.rs`'s
  `FRAME = 5` and `TITLE_HEIGHT = 34`. The same boot's theme latch agrees on the wire —
  `[crispy] theme=us-crispy-modern@0787ba9f frame=5 bevel=1 title_h=34 …` at capture line 11106,
  four lines above.

The example line quoted under **Witness** above was written on 2026-08-22 at `ab168ba2`, before any
flight. boot7f printed it verbatim, field for field.

**The chrome painter ran; it was not stripped.** `[crispy]` latching immediately above `[orinwm1]`
is the wire evidence, and the flown artifact
(`~/unaos-bench/flash/orin/boot7f-nowinsweep-20260825T2034Z-04d46aa/kernel.elf`) carries
`video::wm::paint_window` and `video::wm::draw_title` as reachable text — two `bl` sites each under
`llvm-objdump -d`, not merely present symbols. Any claim that rung 0's window has no frame because
the painter was dead-stripped is **refuted by both measurements**.

**What boot7f does NOT settle: what reached the glass.** A serial capture is a wire witness. Whether
the composited box survives `jd2_console_pump`'s own `Screen` / `pal.render()` blit is an on-glass
question no `[orinwm1]` field answers — see `docs/dev/OS/08_VIDEO/orin-desktop.md` §7. The
instrument for it (`[orinchrome]`, verdicts `CHROME-ON-GLASS` / `CHROME-PARTIAL` /
`CHROME-MISSING` / `COMPOSITE-NOT-ON-GLASS`) landed at `e98d798b`, which is **not an ancestor of
`04d46aae`** and so is not described by this section; the boot7f media predates it and cannot emit
those lines.

## JD1-DC — can the CCPLEX see nvdisplay? (`UNAOS_JD1DC`, default OFF, read-only)

**The question.** Every rung of the Orin display stack above JD1 assumes an answer to one thing
nobody has measured: *can this core see the Tegra234 nvdisplay registers at all, and do they still
hold what the firmware programmed?* JD1 itself does not answer it — it inherits a scanout **address**
from the DTB (`simple-framebuffer`) and paints into that DRAM, so a lit panel proves only that
something is still scanning that memory out. `display_tegra.rs::jd1_dc_survey` was written to answer
it and **has never run**: it sits inside `jd1_survey`, ~70 lines before the BPMP channel exists, and
it must not run without a power-state guard. JD1-DC is that survey given the guard, the ordering and
the verdicts it needs to be fired once and read once.

**What is known going in (2026-08-22, primary sources).** The Tegra234 display controller **is**
directly programmable from the CCPLEX by plain MMIO, and NVIDIA's own UEFI proves it on this board:
`edk2-nvidia`'s `Silicon/NVIDIA/Drivers/NvDisplayControllerDxe/NvDisplayHw.c` does raw
`MmioRead32`/`MmioWrite32` against this aperture — `DISPLAY_FE_SW_SYS_CAP` (+0x0003_0000) to
enumerate heads and SORs, then `DISPLAY_FE_CMGR_CLK_RG`/`_SOR` to program clocks — and the string
`dce` appears **nowhere** in that tree. UEFI sets the mode on this board's DisplayPort, draws its
splash and runs its menu without ever speaking to the DCE. The DCE-RPC path is NVIDIA's *Linux
runtime* driver architecture, one of two that exist; it is not a hardware gate, and the "display is
behind a hypervisor" reports trace to DRIVE OS automotive virtualization, not to Jetson. Since UEFI
reaches this aperture from the CCPLEX here, MB1/MB2's Security Configuration Registers already grant
CCPLEX access by default. The block is the standard NVIDIA `NV_PDISP` rebased to offset 0 of the
`0x1380_0000` aperture (RM's `kdispGetBaseOffset_v04_02()` returns `0x0 - DRF_BASE(NV_PDISP)`), so the
register semantics are the familiar NVIDIA display ones.

**That inverts the reading of one outcome, and the wire says so.** "All-ones / all-zero / garbage"
used to be the expected answer. It is now the *surprising* one: on a board where UEFI demonstrably
drives these registers from this core, a garbage read is a finding about **our** access path — our
aperture/mapping, the domain or clock state at our probe point, or an SCR narrower for us than for
UEFI — and **not** a finding about Tegra234. The `VERDICT=NOT-DECODING` line carries that sentence,
because the next reader of the capture would otherwise conclude "the DCE holds it", which is now
known to be false.

**The guard is the whole safety story.** A read of a power-gated Tegra block is EL3-FATAL — the JX1
event took an SError with `ESR 0xbe000011` (EC=0x2F) and NVIDIA's BL31 printed "Unhandled Exception in
EL3"; the boot ends inside the read and nothing further reaches the wire. So before the **first**
nvdisplay read the probe asks the only authority that knows — BPMP, over the HSP+IVC channel JB1b
proved — via `MRQ_PG CMD_PG_GET_STATE` for the power-domain ids read off the DTB's own `display@`
node, and reads nothing at all unless every one answers `err=0 state=0x1`. There is no CPU-side
register that could answer instead: on Tegra234 the DISP power domain, its ~60 clocks, its resets and
its ISO bandwidth are BPMP's alone. The guard is not belt-and-braces; it is the only way to earn the
first read. **It never powers anything** — `MRQ_PG SET_STATE` is deliberately not reachable from this
feature (`bpmp_tegra` exposes only the getter), because powering or cycling DISP would tear down the
inherited scanout the whole JD1 inheritance rests on and is unrecoverable for that boot. Domain not
ON is a **refusal**, printed and named.

**Not one register is written.** Every nvdisplay access is `core::ptr::read_volatile`; there is no
`write_volatile` in the rung and there must not be — the DCE R5 is live on the other side of that
aperture running 11.8 MiB of authenticated firmware, and a write is a two-writer race against it
(`JD1_DC_PROBE`'s own inherit-don't-reinit rule, one rung out). The census line carries `writes=0` so
the capture certifies it.

**Where it runs, and why that point and no other.** `main.rs::tegra_early_stop`, as the **last
statement of the BPMP block** (appended to the closing line of the `match jb5_ids` that follows
`jb1c_ungate_xusb`). That instruction is the only one in the boot where both ordering constraints
hold:

* **BPMP-first** — the `chan` it borrows is established ~60 lines earlier by `jb1b_ping`; without it
  the guard cannot be asked at all. This is exactly why the probe could not stay at its old site
  inside `jd1_survey`, which runs ~70 lines *before* the channel exists.
* **JD1-first** — the scanout resolution, `map_fb_region`, `fbcon::init` and the `video::WRITER` seed
  are all ~90 lines earlier, so panel, serial and shell are already alive on a framebuffer resolved by
  a pure DTB RAM walk. That ordering is what makes the fail-back **structural** rather than hopeful: a
  probe that goes wrong costs the experiment, not the boot.
* Being *last* in the BPMP block is the third, weaker reason: every other diagnostic that block
  produces has already reached the wire before the one read that could end the boot.

**What lands on the wire — one boot, five distinguishable outcomes.** Exactly one `JD1-DC VERDICT=`
line is printed on every path:

| outcome | witness |
| --- | --- |
| reachable, and we see what UEFI programmed | `JD1-DC VERDICT=REACHABLE — … head+N winM holds START_ADDR 0x279e00000, the very base JD1 inherited` |
| reachable, but no window matched | `JD1-DC VERDICT=DECODES-NOMATCH — … reachability is ESTABLISHED; the scanout is fed from a window this sweep's head model did not cover` |
| all-ones / all-zero / garbage | `JD1-DC VERDICT=NOT-DECODING — … NOT 'the DCE holds the block'. It is a finding about OUR access path` |
| the guard said no — nothing was read | `JD1-DC VERDICT=REFUSED reason=<no-aperture\|no-ids\|no-power-domains\|domain-not-on\|pg-timeout>` |
| EL3-fatal SError inside the read | **no verdict line at all** — the capture ends on `JD1-DC — FIRST TOUCH of a new MMIO class: about to read … @0x…`, which says in as many words that its own silence is the result |

The fifth outcome is why every new MMIO class is announced before it is touched (this platform's own
rule, and why JX1 was diagnosable at all). The first touch is `DISPLAY_FE_SW_SYS_CAP` — UEFI's own
first read on this aperture, hence the best-evidenced safe one available to us and the single most
decisive value on the flight — followed immediately by `JD1-DC — FIRST READ SURVIVED: …`, the one
line that settles the central question. It is also a cross-check on the survey's head model: the
four-heads-at-`0x10000`-stride layout would put head 3 at that very offset, and both cannot be right.

Between them, a `JD1-DC RAW head+… win…:` line per window — **every window, empty ones included**
(the legacy survey skips all-zero windows, and "every window read zero" must not look like "the sweep
never ran"), carrying every field the sweep touches raw plus its T194-layout derivation, so a later
save/restore rung can be reconstructed from these lines alone — and a `JD1-DC CENSUS —
heads=… windows=… all-ones=… all-zero=… WIN_ENABLE=… START==JD1-scanout=… | reads=… writes=0` line.

**The generalised DTB id reader.** The guard needs `display@13800000`'s `power-domains`, and
`fdt_tegra::xusb_ids` was already the right walk with one thing hardcoded — the node-name literal. It
is parameterised as `fdt_tegra::node_ids(dtb, size, mask, node_name)` at that file's tail, and
`xusb_ids` routes **through** it on an armed build via a `#[cfg]`-erased statement appended to its
opening line. Two properties are deliberate: the match is the same substring predicate
`nvdisplay_base` uses, so `b"display@"` resolves the *same* node the aperture came from (the domain
proven ON owns the aperture read — true by construction, not by assumption); and the delegation is
**fall-through, not replacement**, so a `None` still runs the original body and a bug in the generic
reader can cost an armed flight one extra STOP line, never its keyboard. `node_ids` differs from
`xusb_ids` in exactly one behaviour: it also accepts a node whose only BPMP resource is
`power-domains` (for XUSB the two conditions cannot disagree — that node carries nine clocks, JB5
metal-proven).

**Files.** `arch/aarch64/display_tegra.rs` (the probe, the `JD1DC_SCANOUT` latch),
`arch/aarch64/fdt_tegra.rs` (`node_ids`/`node_ids_stop` + the `xusb_ids` delegation),
`arch/aarch64/bpmp_tegra.rs` (`pg_get_state`), `main.rs` (the one appended call), plus the `jd1dc`
feature in `crates/kernel/Cargo.toml` and the `UNAOS_JD1DC` mapping + `arm-tegra-jd1dc` matrix leg in
`arroyo`. This arc's delta is exactly **+1 board leg, +0 mix legs** (board 9 → 10, mix unchanged at 8),
so the first gate run reported **17 → 18 legs**. A peer track landed `arm-tegra-desk` minutes later and
the final gate run reports **19** (11 board + 8 mix), `arm-tegra-jd1dc` green in both polarities. Tail
legs are appended concurrently by three tracks: read the live count off `./arroyo check` rather than
trusting an absolute in prose.

**Default OFF is measured, not argued.** All three edits to already-compiled code are statements
**appended to existing lines** (a `#[cfg]`-erased `if let` inside `xusb_ids`, a `#[cfg]`-erased store
after the `if !sane` block in `jd1_survey`, and a `#[cfg]`-erased call in `tegra_early_stop`), so no
line moves in any file compiled knob-off and no panic `core::panic::Location` shifts — the line-shift
class that silently breaks byte-identity. Measured on the aarch64 kernel built with the jetson feature
set (`ehcihid,tegra,tegrasmp`) either side of the change, in a frozen worktree with a private
`CARGO_TARGET_DIR` (the build is bit-reproducible: same source → same sha, verified twice):

* **objcopy'd loadable image: byte-identical** — `1fec51d822ed23244fc67b316357d108a4c52267586989e89f2fdb992231d775` both sides.
* `.text`, `.rodata`, `.data`, `.bss`: all four allocated sections hash identically.
* the ELF *container* differs by 48 bytes (`8eedcd75…` → `6ad77163…`), entirely in the **non-allocated
  `.strtab`**: LLVM's internal-symbol `.llvm.<module-hash>` suffixes have different digit counts once
  any library source file changes. Nothing loadable moves; the machine executes identical bytes.

QEMU models no Tegra234, so the verdict is **metal-owed** and the probe is **not armed on the
currently-planned flight** — that image already carries other questions. Arm it, alone and attended,
with `UNAOS_TEGRA=1 UNAOS_JD1DC=1` (or `UNAOS_JD1DC=1 ./arroyo esp-jetson`, which forces `tegra`).

> ⚠ **SUPERSEDED 2026-08-25 — the probe has flown.** The paragraph above records the status this
> section carried before the flight and is kept for the reasoning, not for the status. JD1-DC ran on
> Orin metal three times on 2026-08-25 (boot7e twice, boot7f once); the window sweep was EL3-fatal
> both boot7e runs and is gated off at `04d46aae`, and boot7f answered the model question. Results,
> capture lines and the reading law: **FLOWN 2026-08-25** at the end of JD1-DC-MODEL below.

### JD1-DC-MODEL — which register model does this silicon present? (same knob, same guard)

**Why this exists.** The five outcomes above have a hole in them, and it is in the instrument, not in
the silicon. `VERDICT=DECODES-NOMATCH` can be printed for two reasons that point in opposite
directions, and until this rung the wire could not tell them apart:

1. the aperture is live and the scanout is fed from a window the sweep did not cover — *sweep wider*; or
2. the aperture is live, our reads are perfectly legal, and **the register map we read it through is
   Tegra194's while this silicon is Tegra234** — *throw the map away*.

The reason to take (2) seriously is documented, not speculative. Upstream Linux `drm/tegra` — the
source `jd1_dc_survey`'s window offsets are derived from — has **no Tegra234 support at all**: its
`of_match` tables end at `nvidia,tegra194-dc` / `-display` / `-sor`, and `tegra234.dtsi` carries no
`display@13800000` node. NVIDIA's own T234 display driver uses a different model entirely, NVDisplay
class channels (`NVC67D`). Flying a probe whose headline verdict is ambiguous between (1) and (2)
spends an attended bench session on an answer nobody can read.

**What it adds: four more read-only reads and one verdict line on an ORTHOGONAL axis.** `VERDICT=`
answers *does the aperture decode, and did a window hold the scanout base*. `MODEL-VERDICT=` answers
*and through which register map were we reading*. The two are read together:

| `VERDICT=` | `MODEL-VERDICT=` | reading |
| --- | --- | --- |
| `DECODES-NOMATCH` | `NVDISPLAY-CLASS-C670` | the sweep's offsets are wrong, the aperture is not. Replace the window map; do not sweep wider |
| `DECODES-NOMATCH` | `DECODES-NOT-NVDISPLAY` | the opposite — keep the offsets, widen the sweep |
| `REACHABLE` | anything | the T194 offsets are vindicated empirically whatever the class word says, and the disagreement is itself a finding |

The hypothesis under test is that the Tegra234 nvdisplay aperture is the standard NVIDIA `NV_PDISP`
block **rebased to offset 0**, so Tegra byte offset *X* ≡ `NV_PDISP`-relative address *X* ≡
open-gpu-doc "withoffset" address `0x610000 + X`. **No NVIDIA source states that rebasing**; testing
it is the whole point of the rung, which is why a negative gets its own named verdict instead of
being folded into "garbage".

| offset | register | withoffset | what it settles |
| --- | --- | --- | --- |
| `+0x00000` | `NV_PDISP_FE_CLASSES` | `0x00610000` | `CLASS_ID` 31:16, `CLASS_REV` 15:8, `API_REV` 7:4, `HW_REV` 3:0 — **the discriminator** |
| `+0x00060` | `NV_PDISP_FE_HW_SYS_CAP` | `0x00610060` | `HEAD0..7_EXISTS` 0:7, `SOR0..7_EXISTS` 8:15 |
| `+0x00064` | `NV_PDISP_FE_HW_SYS_CAPB` | `0x00610064` | `WINDOW0..31_EXISTS` 0:31 — how many windows the sweep's six-per-head model should have found |
| `+0x004E0` | `NV_PDISP_FE_CHNCTL_CORE` | `0x006104E0` | `ALLOCATION` 0:0, `CONNECTION` 1:1, `PUTPTR_WRITE` 4:4, **`EFI` 5:5**, `SKIP_NOTIF` 9:9, `IGNORE_INTERLOCK` 11:11, `ERRCHECK_WHEN_DISCONNECTED` 12:12, `TRASH_MODE` 14:13, `INTR_DURING_SHTDWN` 15:15 — what UEFI left on the core channel |

All four are quoted from **NVIDIA/open-gpu-doc (MIT)**,
`manuals/{volta/gv100,turing/tu102,ampere/ga102}/dev_display_withoffset.ref.txt`, and the definitions
are **identical in all three architectures** — which is why one wrong-generation guess cannot explain
a match. `CHNCTL_CORE`'s address is independently confirmed in NVIDIA/open-gpu-kernel-modules
`src/common/inc/swref/published/disp/v03_00/dev_disp.h`.

**Two corrections to the plan this rung was written from, both of which changed what gets read.**

* **`+0x30000` is weaker evidence than it looked, and `+0x60`/`+0x64` are the registers that carry
  the claim.** The probe's existing FIRST TOUCH is at `+0x30000`, which edk2-nvidia's `NvDisplayHw.c`
  calls `DISPLAY_FE_SW_SYS_CAP`. That name appears **nowhere** in open-gpu-doc's three display
  manuals or in open-gpu-kernel-modules' `swref/published/disp/*`. What *is* documented there is the
  **aperture**: `NV_PDISP_FE_SW 0x00640FFF:0x00640000` (`disp/v03_00/dev_disp.h`) — i.e.
  `NV_PDISP`-relative `0x30000`, a 4 KiB software-written mirror region. So the existing first read
  is a read of a real named aperture at a *register identity* resting on edk2 plus an inference from
  nouveau's `gv100_disp_init()`, which masks `0x100 << i` at `0x640000` and `1 << i` at `0x640004` —
  the `HW_SYS_CAP` / `CAPB` bit layouts exactly. The hardware registers at `+0x60`/`+0x64` are
  primary-sourced, so they are read too and the two are **cross-checked against each other on the
  wire** (`JD1-DC-MODEL — CAP CROSS-CHECK`). Disagreement there is not an error; it is the finding.
* **`CLASS_ID` reads `0xC670`, not `0xC67D`.** The core-channel class *number* is
  `NVC67D = 0x0000C67D` (`classes/display/clc67d.h`), but the `CLASS_ID` **field** holds the
  "Software Class Number" from `classes/display/README.txt`: the manuals' `NV_PDISP_FE_CLASSES_0`
  reset values are `0xC3700310` (gv100), `0xC5700400` (tu102), `0xC6700410` (ga102). The trailing `D`
  is the core-channel nibble of the class number, not part of the ID in the register. A probe
  comparing against `0xC67D` would never match and would report a live Ampere-class display block as
  an unknown model — the exact confident-wrong-decode this rung exists to prevent.

| `CLASS_ID` | class | generation |
| --- | --- | --- |
| `0xC370` | NVD_20 / `NVC37D` | Volta gv100 |
| `0xC570` | NVD_30 / `NVC57D` | Turing tu10x, tu11x |
| `0xC670` | NVD_40 / `NVC67D` | Ampere ga10x — **the class NVIDIA's own Tegra234 display driver drives** |
| `0xC770` | NVD_40 / `NVC77D` | Ada ad10x |
| `0xCA70` | NVD_50 / `NVCA7D` | Blackwell gb20x |

**The verdicts, and what reachable state makes each print.** A verdict that cannot fail is a defect,
so each is stated with its trigger:

| verdict | prints when |
| --- | --- |
| `MODEL-VERDICT=NVDISPLAY-CLASS-<id>` | `FE_CLASSES` `CLASS_ID` matched the table. The aperture IS `NV_PDISP` at offset 0 and we know which generation |
| `MODEL-VERDICT=NVDISPLAY-CLASS-UNKNOWN-<hex>` | `CLASS_ID` is class-**shaped** (`0xC??0`) but not in the table — a generation newer than the sources. Model confirmed, id deliberately **not** guessed |
| `MODEL-VERDICT=DECODES-NOT-NVDISPLAY` | at least one read returned a non-trivial value, so the aperture answers, but `FE_CLASSES` holds nothing class-shaped. This is what the flat Tegra `DC_*` model predicts — its word `0x000` is `DC_CMD_GENERAL_INCR_SYNCPT`. **It does not CONFIRM the T194 map; it removes the strongest reason to doubt it** |
| `MODEL-VERDICT=DISCRIMINATOR-TRIVIAL` | the aperture answers somewhere but `FE_CLASSES` itself read `0` or `~0`. `CLASS_ID` is hardwired nonzero on every documented generation, so this **refutes** `NV_PDISP`-at-offset-0 — and is **consistent with** the flat `DC_*` model, whose word `0x000` may legitimately read zero on an idle block. Deliberately weaker than `DECODES-NOT-NVDISPLAY` and reported separately |
| `MODEL-VERDICT=UNDETERMINED reason=discriminator-not-read` | other reads answered but `FE_CLASSES` lay outside the declared `reg` size and was never fetched. Undetermined, **not** refuted — no claim about `+0x00000` may be read off that boot |
| `MODEL-VERDICT=NOT-DECODING` | every read returned `0x00000000` or `0xFFFFFFFF`. Leaves the model question UNANSWERED rather than answering it negatively, and says so |
| `MODEL-VERDICT=REFUSED reason=no-reads` | every offset lay outside the DTB-declared `reg` size. Not "the aperture is dead" — "the DTB gave us less aperture than `0x4E4`" |

Each of the four reads also carries its own sub-line with its own named failing condition — zero
heads (*refutes the `+0x60` mapping*), more than four heads (*implausible: Tegra234 documents exactly
two head pixel clocks, `TEGRA234_CLK_NVDISPLAY_P0/_P1`*), zero windows (*the entire sweep is reading
registers that do not exist*), `CHNCTL_CORE` bits outside every documented field (*either this offset
is not that register, or this generation defines fields the sources do not*). `CHNCTL_CORE == 0` is
explicitly called out as **legitimate, not a decode failure** — every field's documented INIT is 0 —
while noting that a lit panel beside a zero here means the scanout is not driven through an allocated
core channel from this register file, which is itself the finding.

**The FIRST-TOUCH / READ-SURVIVED pair is per read, not per rung.** `jd1_dc_model_read` announces
`JD1-DC-MODEL — NEXT TOUCH: about to read <name> @0x…` before each of the four and prints
`READ SURVIVED: <name> @0x… = 0x…` after it. A single pair around all four would leave "which one
killed the boot" unanswerable; with the pair per read, silence names the fatal register.

**Nothing about the safety envelope moved.** The reads are `core::ptr::read_volatile` only — there is
no `write_volatile` in JD1-DC and there must not be; verified in the armed artifact's disassembly,
where `jd1_dc_model_read`'s only non-stack memory access is a single `ldr w9, [x8]` and every `str`
is an `[sp, #…]` spill. Every read is bounds-checked against the **DTB-declared** `reg` size, never a
constant. The probe still sits at the last statement of `tegra_early_stop`'s BPMP block, and all four
new reads happen **inside** the `MRQ_PG GET_STATE` guard, after it has passed and after the existing
FIRST TOUCH has already survived. `MRQ_PG SET_STATE` is not issued, named or reachable from this
rung. The `CENSUS` line's `reads=` count was widened to `swept*9 + 1 + JD1DC_MODEL_READS` so it stays
exact — `writes=0` beside an inexact read count certifies nothing.

**Three in-tree instrument defects fixed in the same pass.**

1. **`display_tegra.rs` no longer calls the `0x10000` head stride "the one bench-confirm number".**
   JD1-DC has never fired, so no nvdisplay register has ever been read on this board and nothing
   about the head layout is bench-confirmed. Both the `jd1_dc_survey` doc comment and the sweep's
   in-function comment now say **T186/T194-derived, not documented for T234, UNCONFIRMED**, and point
   at the rung that tests it. (`MILESTONES.md` repeats the old phrasing and was left alone — it is a
   historical ledger, not a live claim, and it is outside this lane.)
2. **`nvdisplay_base` now says what it assumes about a multi-entry `reg`.** The DRIVE OS T234 binding
   declares **four** entries (`nvdisplay`, `dpaux0`, `hdacodec`, `mipical`); the reader takes
   entry[0] and was correct by luck of ordering, while `PropWords::total_len` — the one datum that
   would have revealed the other three — was captured and never printed. A `#[cfg]`-erased call
   appended to the existing `let reg = …` line now emits `JD1-DC-REG`: `total_len`, the entry count
   it implies, a RAGGED flag if it is not a multiple of 16, every captured `(addr, size)` pair with
   entry[0] marked, and the **`reg-names` byte list** with NUL shown as `|` — which turns "entry[0]
   is the nvdisplay aperture" from an assumption into a wire fact. A missing `reg-names` is reported
   as its own line, because then the ordering claim has no evidence on this board at all.
3. **`node_ids`' silent truncation is now loud, and for `power-domains` it is fatal to the flight.**
   `pick` dropped entries at two invisible caps — `PropWords`' `MAX_WORDS` (20 words = 10 pairs) and
   the destination array (9 clocks / 4 resets / 4 domains). The two properties are deliberately **not**
   treated alike. A truncated `clocks`/`resets` list costs this rung nothing (JD1-DC enables no clock
   and deasserts no reset), so it gets a `JD1-DC-IDS TRUNCATED` line and the walk continues. A
   truncated `power-domains` list destroys the one claim the guard exists to make — it would print
   `GUARD PASSED: all 4 … domain(s) ON` and then read a block whose fifth domain was never asked
   about, and a read of a gated Tegra block is EL3-fatal — so it gets the loud line **and** `None`,
   which the caller already renders as `VERDICT=REFUSED reason=no-ids` with not one nvdisplay
   register read. `total_len % 8 != 0` is reported separately as **RAGGED**: a provider with
   `#power-domain-cells = <0>` yields one-word entries and the odd-index extraction would harvest
   phandles as ids — silent corruption rather than silent loss. This is the same class as the JB5
   finding this function's own comment records, where an 8-slot cap dropped `usb@3610000`'s ninth
   clock without a word on the wire. XUSB is unaffected: its lists (9 clocks, 4 resets, 2 domains)
   fit every cap, and the `xusb_ids` delegation is still fall-through.

**Default OFF is measured again, on this base.** Two private `CARGO_TARGET_DIR`s, the jetson matrix
feature set, only the source varying:

* **objcopy'd loadable image byte-identical** — `ab75577f8aaf183c6cac3b7e826f76986081310cd973257fa55de44babe39bc0` both sides, `cmp` clean.
* **all 10,216 symbol addresses and types identical**; every allocated section header identical (name, address, offset, size, flags).
* the ELF *container* differs by 904 bytes, entirely in the **non-allocated `.strtab`** —
  LLVM's internal `anon.….llvm.<module-hash>` suffixes change digit count whenever any library source
  file changes. Same class as this section's earlier measurement. **Note the shipped `kernel.elf` is
  the unstripped ELF, so its sha256 moves while the bytes the machine executes do not.**
* knob-off, `jd1_dc_probe`, `jd1_dc_model_read`, `nvdisplay_base` and `node_ids` are **absent from the
  image entirely** (0 symbols; positive control `tegra_early_stop` present).
* every new item is `#[cfg(feature = "jd1dc")]` and **none is `pub`** — an ungated `pub fn` was
  measured on this base to perturb the knob-off image by 71,591 bytes even dead-stripped, because a
  lib target makes it public API before `--gc-sections` runs.

**Reachability proven by disassembly, not by the banner.** In the armed image:
`tegra_early_stop` @`0x7f000` → `bl 0x17f300 jd1_dc_probe` at `0x7f52c`; `jd1_dc_probe` (1,136
instructions, 20 `bl serial::__print`) → **four** `bl 0x180714 jd1_dc_model_read` at `0x17f644`,
`0x17f668`, `0x17f68c`, `0x17f6ac` — one per read, `jd1_dc_model` inlined into its caller;
`jd1_dc_probe` → `bl 0xd8310 nvdisplay_base`, which armed is 617 instructions and calls
`serial::__print`, `Fdt::prop_at` and `from_utf8` (the `JD1-DC-REG` census, inlined); `node_ids`
armed is 847 instructions with 8 `bl serial::__print`.

The nearest cheap follow-up, deliberately left out of this rung to keep it to four reads:
`NV_PDISP_FE_CHNSTATUS_CORE` at `+0x00630` (withoffset `0x00610630`), whose `STATE` field has
`_EFI_INIT1 = 0x5`, `_EFI_INIT2 = 0x6`, `_EFI_OPERATION = 0x7` — the live counterpart to
`CHNCTL_CORE`'s configuration bit, from the same `disp/v03_00/dev_disp.h`.

### FLOWN 2026-08-25 — the model question is answered, and the window sweep is gated off

> ⚠ **This subsection supersedes the "Still UNFLOWN" status the JD1-DC and JD1-DC-MODEL sections
> carried until 2026-08-25.** JD1-DC has executed on Orin metal. Nothing above about the register
> *definitions* changed; what changed is that the predictions now have answers.

Source for everything below: the bench serial capture
`~/unaos-bench/capture/line-acm0/orin.log`. **Capture line numbers are the primary anchor**, with
the flight's boot id beside them — the serial line is lossy, two of the runs recorded here lost
their kernel banner to it, and boot boundaries are read off the MB1 coldboot banners rather than
off the kernel banner.

#### The model verdict (boot7f) — the tree's window map is Tegra186/194's and is WRONG for this chip

Every read survived; the discriminator answered on the first flight that reached it.

| capture line | on the wire (quoted) | what it settles |
| --- | --- | --- |
| 11073 | `FIRST READ SURVIVED: DISPLAY_FE_SW_SYS_CAP=0x00100303` | the CCPLEX decodes the aperture with no EL3 abort |
| 11076 | `READ SURVIVED: NV_PDISP_FE_CLASSES (+0x00000) @0x13800000 = 0xc6700410` | `+0x00000` is readable and non-trivial |
| 11083 | `FE_CLASSES=0xc6700410: CLASS_ID(31:16)=0xc670 CLASS_REV(15:8)=0x04 API_REV(7:4)=0x1 HW_REV(3:0)=0x0 -> NVD_40 / class NVC67D` | Ampere ga10x — the `0xC670` row of the `CLASS_ID` table above |
| 11084 | `FE_HW_SYS_CAP=0x00100303: HEAD_EXISTS(0:7)=0x03 (2 head(s)) SOR_EXISTS(8:15)=0x03 (2 SOR(s))` | **2 heads, 2 SORs** — both the "zero heads" and the "more than four heads" failing conditions stayed silent |
| 11085 | `FE_HW_SYS_CAPB=0x0000000f: WINDOW_EXISTS(0:31) -> 4 window(s) exist` | **4 windows** — not a multiple of the sweep's six-per-head model, which is that model's own stated refutation |
| 11086 | `CAP CROSS-CHECK: … -> AGREE` | the `+0x30000` software mirror and the `+0x00060` hardware register hold the same word |
| 11087 | `FE_CHNCTL_CORE=0x00000021: ALLOCATION(0)=ALLOCATE CONNECTION(1)=DISCONNECT PUTPTR_WRITE(4)=0 EFI(5)=ENABLE` | **UEFI left the core channel flagged EFI-owned** |
| 11088 | `MODEL-VERDICT=NVDISPLAY-CLASS-C670` | the aperture at `0x13800000` **is** `NV_PDISP` rebased to offset 0, and this silicon presents NVD_40 / `NVC67D` |
| 11089 | `JD1-DC CENSUS — heads=0 windows=0 all-ones=0 all-zero=0 WIN_ENABLE=0 START==JD1-scanout=0 \| reads=5 writes=0` | five reads, **zero writes**, and the count is exact |
| 11090 | `VERDICT=DECODES-NOMATCH` … `0 window(s) at WIN_ENABLE=1 out of 0 swept` | the sweep contributed nothing, because it is gated off (below) |

**Reproduced three times, not once.** The same four reads returned the same four words on both
boot7e runs before each died on the sweep — capture lines 8780/8787-8792 and 9928/9935-9940 carry
`FE_CLASSES=0xc6700410`, `FE_HW_SYS_CAP=0x00100303`, `FE_HW_SYS_CAPB=0x0000000f`,
`FE_CHNCTL_CORE=0x00000021` and `MODEL-VERDICT=NVDISPLAY-CLASS-C670` verbatim. The verdict does not
rest on a single boot.

**The consequence, stated plainly: `jd1_dc_survey`'s window offsets — derived from Linux
`drm/tegra` `hub.c`, whose `of_match` ends at `tegra194` — do not describe this block.** The
`NVDISPLAY-CLASS-C670` / `DECODES-NOMATCH` pair is exactly the first row of the two-verdict reading
table above: *replace the window map, do not sweep wider*. Any rung that wants window state takes
it from the `NV_PDISP` model.

#### boot7e (twice) — the window sweep is EL3-fatal on this silicon

Both runs announced the touch and died inside it. Identical text, identical syndrome:

| run | announce | fault |
| --- | --- | --- |
| boot7e, run 1 | capture line 8793: `:: tegra: JD1-DC — head+0x0: about to read win0 WIN_OPTIONS @0x13802e00 (new decode region — announce before touch) ::` | capture line 8794 `Unhandled Exception in EL3.`; 8797 `x1 = 0x00000000be000011`; 8835 `esr_el3 = 0x00000000be000011` |
| boot7e, run 2 | capture line 9941, the same line verbatim | capture line 9942 `Unhandled Exception in EL3.`; 9945 `x1 = 0x00000000be000011`; 9983 `esr_el3 = 0x00000000be000011` |

`0xbe000011` is EC=`0x2F`, the JX1 SError signature, printed by NVIDIA's BL31 and not by this
kernel. **The offset is inside the DTB-declared aperture and every bound the probe checks was
satisfied**: `0x13802e00` is `nvdisplay_base + 0x2e00`, well inside the `size=0xeffff` the DTB
declares, so the existing bounds check passed and was right to pass. The fault is not an
out-of-range read; it is a read of a sub-region this silicon does not decode from the CCPLEX.

The sweep is gated off at `04d46aae` (`tegra: JX1-WINSWEEP`); the gate and the conviction are
recorded at the sweep itself, `arch/aarch64/display_tegra.rs:758-774`.

#### The reading law this cost bought

**No bounds check could have caught it, and none was missing.** The probe's safety envelope — every
read bounds-checked against the DTB-declared `reg` size, never a constant — held on both fatal boots
and would hold again. A register can be inside a declared aperture, correctly addressed, and still
be EL3-fatal to touch: "in range" and "decodable" are different properties, and only the second one
matters to BL31.

**What made it one boot instead of a bisect was the FIRST-TOUCH announce.** The per-read
announce/survive pair means silence names the fatal register directly — capture line 8793 is the
last line of that run, so the fatal read is a single address rather than a candidate set. That is
the whole return on the pair-per-read discipline documented above, and it is why the pair stays per
read and not per rung.

**The discriminator explained the fault as well as recording it.** `MODEL-VERDICT=NVDISPLAY-CLASS-C670`
beside `FE_HW_SYS_CAPB=0x0000000f` (4 windows, against a six-per-head model) says the sweep was
reading a register map that does not describe this chip, so the EL3 abort is what a wrong-generation
offset *should* produce rather than an unexplained hazard.

#### Licensing and provenance for the replacement register map

The permissive reference path is the only one in use, and it is sufficient:

| source | licence | role |
| --- | --- | --- |
| NVIDIA/open-gpu-doc | MIT | `dev_display_withoffset.ref.txt` for gv100 / tu102 / ga102 — the register and field definitions quoted throughout this section |
| NVIDIA/open-gpu-kernel-modules | MIT | `swref/published/disp/v03_00/dev_disp.h`, `classes/display/clc67d.h` — the independent confirmation of `CHNCTL_CORE`'s address and of the class numbering |
| OE4T/nv-kernel-display-driver-source | MIT per file | the Tegra-side display driver source, for the T234 channel model |

**GPL Linux sources are not used, and would not help.** `drm/tegra` is the map that just proved
wrong for this silicon — its `of_match` ends at `tegra194` and it documents the wrong generation —
so the licence question and the correctness question point the same way.

**Separately, and unchanged: GA10B GPU-core acceleration remains closed.** Its microcode is signed
and encrypted with boot-ROM-enforced verification, so no permissive path opens it. That bounds the
GPU, not the display engine — nvdisplay and the DCE are a different block, and nothing on the
desktop ladder needs the GPU (`docs/dev/OS/08_VIDEO/orin-desktop.md` §4).

### FLOWN 2026-08-25 (boot7g) — JX2-NVC67D: the channel census answers, and the firmware still owns the display

The rung that replaced the Tegra186/194 window sweep. Where JD1-DC-MODEL asked *which manual
describes this block*, JX2-NVC67D asks the only question the FE block can actually answer once that
manual is known: **which display channels did the firmware leave alive, and do we own any of them?**

Source: `~/unaos-bench/capture/line-acm0/orin.log`, boot id `boot7g`, media
`boot7g-clickchrome-20260825T2124Z-1f2545c` (image built at `1f2545cb`). **Capture line numbers are
the primary anchor.** The slice runs from the MB1 coldboot banner at capture line 11542 to line
13151; the sitting was still appending when this was folded, so later content is unscored here.

**Why there is nothing to sweep.** NVD_40 / `NVC67D` window *surface* state is CHANNEL state,
pushed as methods (`NVC67D_UPDATE` at method `0x200`, `clc67d.h`), not MMIO at any offset. The
rung's own opening line says so, capture line 12576:

> `NOT ONE REGISTER IS WRITTEN and NO CHANNEL IS OPENED: FE_CHNCTL_CORE bit 5 says the core channel
> is EFI-owned and it is feeding the panel this console is on`

Offsets come from NVIDIA/open-gpu-doc `manuals/ampere/ga102/dev_display_withoffset.ref.txt`, not
from Linux `drm/tegra` `hub.c` — the map the previous rung convicted.

#### Every read survived — 26 announce/survive pairs, zero silences

The per-read `NEXTTOUCH` / `READSURVIVED` discipline that made boot7e's fatal register a single
address rather than a candidate set was applied to all 26 reads of this rung. **26 `NEXTTOUCH`
lines, 26 `READSURVIVED` lines, no unmatched announce** — the count is exact, and it includes the
one this rung flagged as its own new-page risk:

```
JX2-NVC67D NEXTTOUCH: about to read NV_PDISP_FE_RM_INTR_STAT_HEAD_TIMING(i) (+0x01c00 + i*4, FIRST TOUCH OF THE 0x611xxx PAGE) index=0 @0x13801c00 …
JX2-NVC67D READSURVIVED: NV_PDISP_FE_RM_INTR_STAT_HEAD_TIMING(i) (+0x01c00 + i*4, FIRST TOUCH OF THE 0x611xxx PAGE) index=0 @0x13801c00 = 0x00000007
```

(capture lines 12635 and 12636). The `0x611xxx` page had never been touched from the CCPLEX on this
silicon; it decodes.

#### The read table

| capture line | register | value | reading |
| --- | --- | --- | --- |
| 12578 | `NV_PDISP_FE_CHNSTATUS_CORE` (+0x00630) | `0x20070000` | `STATE(20:16)=0x07` → **`EFI_OPERATION`** — the core channel is in a firmware-owned running state |
| 12581 | `NV_PDISP_FE_CHNCTL_CORE` (+0x004e0, re-read) | `0x00000021` | `ALLOCATION(0)=1 CONNECTION(1)=0 EFI(5)=1` — unchanged from boot7f, so the firmware did not move the channel between rungs |
| 12584 | `NV_PDISP_FE_IP_VER` (+0x00018) | `0x04020000` | `MAJOR=4 MINOR=2` — NVDisplay IP rev 4.2; a MAJOR of 4 corroborates NVD_40 from a second hardwired word, independent of `FE_CLASSES` |
| 12587 | `NV_PDISP_FE_MISC_CONFIGA` (+0x00074) | `0x00404202` | `NUM_HEADS=2 NUM_SORS=2 NUM_WINDOWS=4` — **agrees with boot7f's `FE_HW_SYS_CAP`/`CAPB` census**, which is the cross-check that says both offsets are the registers this rung thinks they are |
| 12590 | `NV_PDISP_FE_HW_LOCK_PIN_CAP` (+0x00068) | `0x00000020` | `SCAN_LOCK_PINS=2` — a cheap independent check on the access path |
| 12594 | `NV_PDISP_FE_CHNCTL_WIN(0)` (+0x004e4) | `0x00000001` | `ALLOCATION=1` — **window channel 0 is allocated** |
| 12603 / 12612 / 12621 | `NV_PDISP_FE_CHNCTL_WIN(1..3)` | `0x00000000` | `ALLOCATION=0` — windows 1, 2 and 3 are not allocated |
| 12597 | `NV_PDISP_FE_CHNSTATUS_WIN(0)` (+0x00664) | `0x24010100` | `STATE(19:16)=0x1` → `UNCONNECTED`, `UPD_STATE=IDLE`, `READ_PENDING=YES` |
| 12606 / 12615 / 12624 | `NV_PDISP_FE_CHNSTATUS_WIN(1..3)` | `0x21000100` | `STATE=0x0` → `DEALLOC`, `FIRSTTIME=YES` — never used since reset |
| 12600 / 12609 / 12618 / 12627 | `NV_PDISP_FE_CHNSTATUS_WINIM(0..3)` | `0x20010000`, then `0x21000000` ×3 | the window IMMEDIATE siblings track their window channels exactly |
| 12630 / 12633 | `NV_PDISP_FE_CHNSTATUS_CURS(0..1)` | `0x01000000` | both cursor channels `DEALLOC` |
| 12636 / 12639 | `NV_PDISP_FE_RM_INTR_STAT_HEAD_TIMING(0..1)` | `0x00000007` / `0x00000000` | head 0 has `LOADV`, `LAST_DATA` and `VBLANK` latched, head 1 nothing — **the raster generator has been running on head 0**, which corroborates the inherited scanout coming from the display block rather than from the framebuffer |
| 12642 / 12645 / 12648 / 12651 / 12654 | `RM_INTR_STAT_EXC_WIN` / `EXC_WINIM` / `EXC_OTHER` / `CTRL_DISP` / `OR` | all `0x00000000` | no exception is latched on any channel the firmware owns |

**The `WIN(0)` asymmetry is the finding of the walk.** `CHNCTL_WIN(0)=1` against `1..3=0`, and
`CHNSTATUS_WIN(0)=0x24010100` (`UNCONNECTED`) against `WIN(1..3)=0x21000100` (`DEALLOC`,
`FIRSTTIME=YES`): exactly one window channel has ever been allocated on this boot, and it is not
ours. **`CHNCTL_WIN` carries no owner field**, and the rung says so rather than guessing — on
`NVC67D` a window's head binding is set by the *core*-channel method
`NVC67D_WINDOW_SET_CONTROL(a)_OWNER` (`clc67d.h`), so window-to-head binding is not readable from
the FE block at all.

#### The verdict, and the consequence it states

Capture line 12656, boot7g:

```
JX2-VERDICT=EFI-OWNED-LIVE — CHNSTATUS_CORE=0x20070000, STATE=0x07 -> EFI_OPERATION. The core
channel is in a firmware-owned state, which corroborates FE_CHNCTL_CORE bit 5 (EFI=1) from the
opposite side of the block: two independent registers agreeing that the firmware still drives this
display. CONSEQUENCE: the inherited scanout JD1 is drawing into is presented by a channel WE DO NOT
OWN, so the next display rung is a deliberate handoff — allocate our own window channel and bind it
with NVC67D_WINDOW_SET_CONTROL_OWNER through a core channel we have taken — never an opportunistic
MMIO poke. WHAT THIS DOES NOT MEAN: it does not say the handoff will work, only that nothing is
currently free for the taking.
```

The corroboration is the load-bearing part: `CHNCTL_CORE` bit 5 is a *configuration* bit and
`CHNSTATUS_CORE` `STATE` is a *live* state field, in different registers, and they agree. One of
them alone could be a stale flag; both together are the firmware actually driving the panel.

**The binding rule for every future display rung on this chip, stated once:** the handoff is
deliberate — take a core channel, then bind a window with `NVC67D_WINDOW_SET_CONTROL_OWNER`.
**Never an opportunistic MMIO poke.** The `EFI-OWNED-LIVE` verdict is what makes that a rule rather
than a preference: there is nothing free to take.

#### The JX1 false cause is now retracted ON THE WIRE

Two lines on this flight close the loop the JX1 gate opened, and both are the instrument correcting
its own earlier reading rather than a doc note about it.

`JX2-SWEEPDISABLED`, capture line 12657:

> `the Tegra186/194 window sweep below is GATED TO AN EMPTY SLICE and DOES NOT RUN. Every count it
> feeds is therefore zero BY CONSTRUCTION (swept=0 enabled=0 all_ones=0 all_zero=0 heads=0), not by
> measurement: nothing was read, so nothing could match.`

and the retraction inside `JD1-DC VERDICT=DECODES-NOMATCH`, capture line 12659:

> `the earlier reading of swept=0 as 'the aperture held the FE capability word but no complete
> head-0 window bank' was a FALSE CAUSE and is retracted here. Nothing was swept, so nothing could
> match, and this verdict says NOTHING about where the scanout is fed from. That question moved to
> the JX2-VERDICT= line above.`

The census beside it, capture line 12658, is `heads=0 windows=0 … | reads=5 writes=0` — five reads,
**zero writes**, unchanged. **This is the fix being wire-proven, not merely committed:** a reader of
this capture cannot mistake a gated-off zero for a measured zero, because the log says which it is
at the point of reading.

#### What boot7g does NOT establish about the display engine

* **Nothing about the handoff.** No channel was opened and no register was written. `EFI-OWNED-LIVE`
  says the firmware holds the display; it says nothing about whether taking it from the firmware
  will work.
* **Nothing about window-to-head binding.** It is not in the FE block. Any claim about which window
  feeds which head has to come from the core channel, which we do not own.
* **The desktop side of the same flight** — rung 3 routing on metal and the `CHROME-ON-GLASS`
  read-back — is recorded in
  [`../08_VIDEO/orin-desktop.md`](../08_VIDEO/orin-desktop.md) §3.8.1, not here.

**Reproduced on boot7h (2026-08-25, image `68c47585`), second flight:** the full JX2-NVC67D pass
ran again with every NEXTTOUCH read survived and the same verdict —
`JX2-VERDICT=EFI-OWNED-LIVE — CHNSTATUS_CORE=0x20070000, STATE=0x07 -> EFI_OPERATION` (capture
line 14273), `JX2-SWEEPDISABLED` (14274) and the `DECODES-NOMATCH` retraction (14276) beside it.
The channel census is a two-flight result; both non-establishment bullets above stand unchanged.
## ORIN-BSPTICK — a periodic EL1 tick on the boot core (**default ON for tegra**; `UNAOS_NOBSPTICK` opts out)

**Candidate B arc 1** of the SMP redesign (Peter's 2026-08-25 ruling: highest performance, which
orders B first among the code arcs). The Orin boot core post-JM6 has taken exactly ONE interrupt at
EL1 in its life — the IRQEL-RT one-shot proof, which arms a single CNTP tick, witnesses it, and
self-disarms, leaving the terminus with no clock. This knob replaces "once, then silence" with a
standing 250 Hz periodic CNTP tick at EL1 that stays live across `run_capstone_boot_core`: the
first periodic EL1 interrupt this terminus has ever taken, and the clock Candidate B arc 2 (the
`run_bsp` swap + `SCHED_ACTIVE`) and Candidate A's supervisor both require.

### The JM6 disarm, re-derived rather than reused

The drop asm (`boot_tegra.rs`) writes `msr cntp_ctl_el0, xzr` for two stated reasons. **(1) "the
shared `__vec_irq` would FAULT if an IRQ were taken at EL1 (it reads ELR_EL2/SPSR_EL2)"** — dead
since `0a60e260` made the tegra `__vec_irq` bank ELR/SPSR by runtime `CurrentEL`; the IRQEL-RT
one-shot exists precisely to prove that bank live at EL1, and this tick rides the same vector,
armed only after the post-drop `exceptions::install()` (VBAR_EL1). **(2) "CAPSTONE runs
cooperatively"** — a preference, not a constraint, and it survives: on the tegra (not-`baremetal`)
build `gic::handle_irq_v3`'s timer arm calls only `on_tick` (`timer_preempt` is `baremetal`-gated;
`SCHED_ACTIVE` has no tegra setter), so a tick re-arms TVAL and bumps counters but can never
context-switch. The remaining hazards, each checked: **serial** — `_print` masks IRQs around the
port lock and IRQ-context prints are `try_lock` + staging ring, so a tick landing mid-print cannot
deadlock; **EL0** — the 0x480 lower-EL IRQ vector routes to the same banked `__vec_irq`
(metal-proven on the Pi's preemptive path); **idle** — `LIVE` stays false, so `arch::hlt`'s
timerless-core poll-spin decision (JD3, what keeps the pump's synchronous USB reads progressing) is
untouched; **AP cross-talk** — below.

### The IRQEL-CORE trap, re-applied

The five ORIN-SMP-3 secondaries each arm their own 250 Hz PPI 30 routed to EL2 and enter the same
`on_tick` dispatch ~1250x/s. Against machine-global state, an AP consumes the boot core's
instrument with probability ~1 — the exact defect that burned the one-shot proof's first shape
(boot 5c). Every piece of state this knob adds is therefore scoped to the arming core's
`cpu_index` (`BSPTICK_CORE`, the `EL1_PROOF_CORE` pattern): `bsptick_witness` returns before
touching anything on any core but the armer, so AP ticks fall through unchanged. The global
side-effect that does return is deliberate and owned: the boot core resumes advancing the shared
monotonic `TICKS` (frozen since the JM6 disarm) exactly as it did at EL2 — it is the global-clock
owner (`arm_this_core`, not `arm_this_core_ap`), and the APs stay local-only tickers.

### Witness

`[orinbsptick]` (13 bytes — over the 8-byte immediate-encode floor, so `strings` on the objcopy'd
image can see it). The arming banner prints before the unmask (serial lock free when the first
tick's witness fires, the one-shot's own ordering), then the per-tick witness emits at tick 1 (the
one-hit "the arm delivered") and every 250th tick (~1 line/s), carrying **count + re-measured
CurrentEL + cpu**: the count advancing is what the one-shot could never say (periodic, not once),
and an EL2 reading would mean HCR_EL2.IMO regressed — reported, not assumed away.

### Gating and verification status

Sites: `timer.rs` tail (`el1_bsptick_start`, `bsptick_witness`, two statics, all
`all(tegra, bsptick)`), one statement appended to `on_tick`'s closing line, one statement appended
to `main.rs`'s terminus line (the Location-shift convention: zero source lines added before any
panic Location in either file). Armed polarity type-checked by the `arm-tegra-bsptick` matrix leg
(`arm-tegra` verbatim + `bsptick`, the smpmark shape).

Verified 2026-08-25 at exec-smpb (QEMU/build only — **not yet flown on metal**):

* `UNAOS_TEGRA=1 ./arroyo check` green, 24 legs **as of this arc** (15 board + 9 x86 mix; this arc +1 board leg);
* `./arroyo test-arm` green (default virt image; `[orinbsptick]` correctly absent);
* knob-off byte-identity **measured**: `llvm-objcopy -O binary kernel.elf` sha256
  `6ca63b9e677cf8cc28aae54fb4bd6f404a427358a0de234da31fae609dce4172` at baseline `b710fe4c` and
  with this arc applied, identical; armed image differs and carries both `[orinbsptick]` format
  strings (`strings`-proven reachable, 0 hits knob-off).

What the metal flight must show: the arming banner at EL1 on cpu 0, tick 1, and the 1 Hz count
advancing while the JD2 console stays interactive (the tick must not perturb the pump). What this
arc deliberately does not do (arc 2, gated on the sched.rs peer grant): no `run_bsp` swap, no
`run()` entry on the boot core, no `SCHED_ACTIVE`, no preemption, no placement change.

## ORIN-BSPRUN — the boot core joins `run()` (**default ON for tegra**; `UNAOS_NOBSPRUN` opts out)

**Candidate B arc 2** of the SMP redesign (Peter's 2026-08-25 highest-performance ruling; arc 1 =
§ORIN-BSPTICK, `72d3d36e`). Arc 1 gave the post-JM6 boot core a standing 250 Hz EL1 clock and
deliberately left dispatch `on_tick`-only; this arc is where the clock starts to mean something.
`UNAOS_BSPRUN=1` swaps the tegra terminus from the cooperative, never-preempted
`run_capstone_boot_core(0)` drive loop to `sched::run_bsp_tegra(0)` (sched.rs tail), which:

* sets `SCHED_ACTIVE` — **the first tegra setter this flag has ever had** (the only other aarch64
  setter is the Pi-only `start_aps`), un-gating `timer_preempt` and, through it,
  `load_witness_tick`;
* enters `run_bsp` → `mark_online(0)` → `run()`: core 0 gains `drain_due_sleepers` (a task that
  sleeps on core 0 is no longer parked in `SLEEPERS[0]` forever), `try_steal`, the idle fold, the
  `SCHED_PASSES` heartbeat, and membership in `ONLINE_MASK` — a legal `CPU_AUTO`/steal target for
  the first time (F3's second half, per the design doc);
* arms preemption delivery: `gic::handle_irq_v3` gains an `all(tegra, bsprun)`-gated post-EOI
  `timer_preempt` call on the timer INTID, appended ON the EOI line (the v2/`baremetal` path's
  proven ordering — on_tick re-arms and deasserts the level, EOI deactivates, preempt may
  context-switch; and the Location-shift convention, zero source lines added).

The result, on an armed boot: preemption and the `:: SCHED: load ::` / `[pulse5]` / `[spin1]`
witness train exist on this board for the first time (F4 — `load_witness_tick`'s only caller is
`timer_preempt`, which no-ops until `SCHED_ACTIVE`; the train has never printed a tegra line). The
four-core print/scan widen the design doc names as this arc's dependency was already landed by
SMPINSTR (`a50358f0`): `load_columns`, `load_witness_emit`, `pulse5_witness` and the `[spin1]`
sweep are all `NUM_CPUS`-derived. (`storm_probe` keeps a `NUM_CPUS.min(4)` bound — a different
instrument, the storm verb's, and not part of the named dependency.)

### The knob rule — `bsprun` REQUIRES `bsptick`, enforced twice

`timer_preempt` only ever runs from the timer IRQ, so preemption without the periodic EL1 tick is
a flag with no clock: `SCHED_ACTIVE` true, zero preemptions, zero witness lines — false confidence
by construction. arroyo's `UNAOS_BSPRUN=1` mapping therefore arms **both** features
(`bsprun,bsptick`), and a `compile_error!` at sched.rs's tail refuses a hand-rolled `bsprun`
without `bsptick` (verified firing: `--features tegra,tegrasmp,bsprun` errors with the ORIN-BSPRUN
message). The converse is free and meaningful: `bsptick` alone is exactly arc 1 — tick,
bookkeeping, terminus cooperative. `Cargo.toml` deliberately does NOT write
`bsprun = ["bsptick"]`: the matrix leg names both features explicitly so its line IS the
configuration it compiles, and a split list should fail loudly, not be silently widened.

### What preemption can now interrupt that it never could (JB-CAPSTONE-GUARD accounting)

The tegra queue is already non-empty at the terminus — `jd2_console_pump` (xHCI poll, panel,
console, shell dispatch, click routing) is staged and infinite — so the swap turns the only
interactive task this board has from cooperatively-yielding into preemptible: a quantum expiry can
land mid xHCI event drain, mid console repaint, mid shell command. Soundness, hazard by hazard:
**serial** — `_print` masks IRQs around the port lock, IRQ-context prints are try_lock + staging
(no preemption mid-hold, no deadlock); **run queues** — every rq section is IRQ-masked (WEDGE-4),
and `timer_preempt` carries the `IN_RQ_SECTION` tripwire; **EL0** — quantum preemption through the
0x480 lower-EL vector is the Pi's metal-proven path, riding the same runtime-banked `__vec_irq`;
**video/WM locks** — the pump can now be preempted while holding one, but no other core-0 task
touches video state today, so there is no contender to deadlock with (the arc that adds one must
re-derive this); **APs** — the IRQEL-CORE audit at the gic.rs call site: `timer_preempt` gates on
`SCHED_ACTIVE` then indexes only per-cpu words by the caller's own `cpu_index`; an EL2 AP with an
empty queue takes the null-`current` early return, and the one shared word it advances (the load
witness cadence) is that witness's designed multi-core aggregate, exactly as on the 4-core Pi.

What an armed boot gives up, stated: `run_bsp_tegra` bypasses `run_capstone_boot_core`, so no
CAPSTONE is spawned (on tegra it only ever ran interleaved with the pre-staged pump) and the
cooperative terminus's baseline emits are skipped — the two that prove reader linkage
(`el0_refusal_rollup`, `load_witness_emit`) are re-emitted by `run_bsp_tegra` before `run()`
entry, un-preempted by construction (the `SCHED_ACTIVE` store comes after them).

### The EL0-EL1CORE refusal closes here, and that was never stated (orin 16, 2026-09-06)

`UNAOS_BSPRUN=1` also answers Peter's glass complaint — *"i cannot launch apps from cmd line (no
core is at el1)"* — and until orin 16 no line of code or documentation said so.

The refusal is one predicate. `shell.rs`'s `bg` verb calls `syscall.rs::spawn_user_image_bg`, whose
first act is `sched::el0_placement_possible(CPU_AUTO)`; that is

```
any(c in 0..NUM_CPUS) { ONLINE_MASK[c] && el1_core(c) }
```

and on the shipped Orin image **both halves are false for different reasons**. Cores 1-5 are in
`ONLINE_MASK` (their `secondary_run` calls `mark_online`) but replay the BSP's EL2 regime and are
never stamped into `EL1_CORE_MASK`. Core 0 **is** stamped at EL1 by the JM6 drop (`main.rs`
EL0-EL1CORE stamp; `[el0core] el1 core MEASURED: cpu=0 mask=0x1`) but is **not** in `ONLINE_MASK`,
because the cooperative terminus `run_capstone_boot_core(0)` never calls `mark_online`. The
conjunction is therefore empty, and every `bg` returns *"no core is at EL1 to host a background EL0
task on this platform (EL0-EL1CORE)"*.

`run_bsp_tegra` supplies the missing half. It is the only tegra caller of `mark_online(0)`, so with
`bsprun` armed the conjunction is satisfiable at core 0 for the first time and `bg` should be
accepted. **Should** — this is a code-level derivation, not a flight result; it is `fixed-unflown`
exactly like the rest of the arc, and the two witnesses below exist so the flight can score it.

Note what this does NOT change: `el1_core` still answers `false` for cores 1-5, so an EL0 tenant
still runs only on the boot core. Candidate C (`orinel1ap`) is what widens that.

### Witness

`[orinbsprun]` (12 bytes, over the 8-byte immediate-encode floor) — the terminus banner, printed
once, before the `SCHED_ACTIVE` store (so it cannot itself be the first preempted print). The
arc's real payload witness is the load train itself. Arc 1's `[orinbsptick]` arming banner is
cfg!-split so it stops claiming "no preemption" on a `bsprun` image.

`[bsprun]` (orin 16) — the two lines that make the paragraph above scoreable instead of argued.
Both live at sched.rs's FILE TAIL and are reached from statements APPENDED to lines that already
existed, so no panic `Location` above them moves:

* `:: [bsprun] host core=0 el=1 -> HOSTING (online=0x… el1cores=0x1; predicate =
  el0_placement_possible(CPU_AUTO) …) ::` — emitted by `run_bsp_tegra` after a `mark_online(cpu)`
  hoisted onto the `SCHED_ACTIVE` store line, so the predicate is **measured at the instant it
  becomes true** rather than predicted. `CurrentEL` is re-read here rather than inherited from the
  JM6 stamp, on `mark_el1_core`'s own reasoning. A `REFUSING` verdict is a falsified premise for
  the whole arc, not a cosmetic miss. Why the existing `[el0core] rollup:` could not serve: it is
  emitted by `run_bsp_tegra` **before** `mark_online`, so it reports the pre-join state forever.
* `:: [bsprun] el0 first-run '<task>' on core N — CurrentEL EL1 checked, eret to EL0 ACCEPTED
  (n=…) ::` — the ACCEPT half of `user_task_trampoline`'s EL0-EL1CORE guard, which has had a voice
  only when it REFUSES since the guard was written. Without it a flight cannot distinguish "an EL0
  task first-ran at EL1 on the boot core" from "nobody launched one". Rate-limited at 8 lines with
  the cap announced once (`EL0_REFUSE_LOG_MAX`'s terms; the count itself is uncapped).

The shell's accept line already existed and needs nothing: `:: BGRUN: bg <path> — loaded N bytes,
entry 0x…, pid=… slot=… DETACHED ::` (`shell.rs`), paired with `:: BGRUN: bg <path> — rejected
(…) ::` on the other branch.

Gating: `bsprun_hosting_witness` is `all(tegra, bsprun)`; the EL0 pair is
`all(tegra, bsprun, aarch64_el0)` so the EL0-less `arm-tegra-bsprun` leg compiles neither the fn
nor a call to it. That cross — `bsprun` × `tegra_el0`, which **is** the flight image — was compiled
by no leg, so orin 16 adds `arm-tegra-bsprun-el0` (`arm-tegra-bsprun`'s list verbatim +
`tegra_el0`), the `arm-tegra-supstate` / `arm-tegra-supstate-el0` pattern.

Measured 2026-09-06 (orin 16, still **not flown on metal**): `./arroyo check` exit 0, 46 legs, both
`arm-tegra-bsprun` and `arm-tegra-bsprun-el0` green; `./arroyo test-arm 60` and the x86 `./arroyo
test` exit 0; Pi `kernel8.img` sha256
`d73a8981d65bd24e254567934f0f2d21b3307b4a761408618d576623e2669fb0` identical before and after
(`cmp` clean), and the knob-off jetson objcopy'd loadable image identical at
`a052a27502b2fefe847fbfb37354106a468fff4ad85cc2d14bccd5efb94c6f40` (only the non-loadable
`.strtab` differs in the ELF container). The armed image
(`witness,ehcihid,holocron,tegra,bsptick,bsprun,orinclick,tegra_el0,tegrasmp,orinrender,desktop_firmware,orinrx,deskcascade`)
carries `[bsprun] host core=` ×1, `[bsprun] el0 first-run` ×2, `[orinbsprun]` ×1 and
`[orinbsptick]` ×2 — `strings`-proven on `target/aarch64_esp/kernel.elf`.

### Gating and verification status

Sites: `main.rs` terminus line (cfg-selected swap, zero lines added), sched.rs FILE TAIL
(`run_bsp_tegra` + `compile_error!` + orin 16's `bsprun_hosting_witness` / `bsprun_el0_first_run`,
all `all(tegra, bsprun)` — the run-loop/terminus region; no spawn-path site), sched.rs
`user_task_trampoline`'s EL0-EL1CORE guard (orin 16, the accept-half call appended to the guard's
closing brace, `all(tegra, bsprun, aarch64_el0)`), `gic.rs` EOI line (post-EOI `timer_preempt`,
`all(tegra, bsprun)`), `timer.rs` banner truth-split. Armed polarity type-checked by the
`arm-tegra-bsprun` matrix leg (`arm-tegra` verbatim + `bsptick,bsprun`) and, for the EL0 cross that
is the actual flight image, by `arm-tegra-bsprun-el0` (orin 16; the same list + `tegra_el0`). The
bsprun-without-bsptick polarity is compiled by NO leg — it is the `compile_error!`'s job.

Verified 2026-08-25 at exec-smpb2 (QEMU/build only — **not yet flown on metal**):

* `UNAOS_TEGRA=1 ./arroyo check` green, 27 legs **as of this arc** (18 board + 9 x86 mix; this arc +1 board leg =
  `arm-tegra-bsprun`);
* `./arroyo test-arm` green knob-off AND with `UNAOS_BSPRUN=1` (virt image byte-inert: every site
  tegra-gated; `[orinbsprun]`/`[orinbsptick]` correctly absent from the armed virt log);
* knob-off byte-identity **measured**: `llvm-objcopy -O binary kernel.elf` sha256
  `c3ae5a49ed2427fd1bf4d0daf95307cb2cbad2929bc31c72b45287dcaf980518` at base `00124d1b` and with
  this arc applied, identical (`cmp` clean); armed image
  (`04201e5e7c94f660fce8445b6f17902c5d2a9be7fca43945b69afc0ff73e7d2f`) carries `[orinbsprun]`
  exactly once (`strings`-proven; 0 hits knob-off) plus both `[orinbsptick]` strings (the mapping
  folded `bsptick` in, as the knob rule requires).

What the metal flight must show (a later image, not this arc's job): the `[orinbsprun]` banner,
the first real `:: SCHED: load ::` / `[pulse5]` emission on Orin silicon, and the JD2 console
still interactive under preemption — a keystroke and a click surviving quantum expiry is the whole
point. Added orin 16, because it is the half Peter actually asked for: `[bsprun] host core=0 el=1
-> HOSTING` at the terminus, then `bg /fat/vug.elf` accepted (`BGRUN: … loaded … pid=`, NOT
`rejected (… EL0-EL1CORE)`) and `[bsprun] el0 first-run` naming the tenant. Prerequisite for that
half: `bsptick` must have flown (it did, 2026-09-06 — tick1 PASS, `tmax=33000`, `exceptions=0`,
`el2=0`), because `bsprun` without a live tick is `SCHED_ACTIVE` with no clock.
The flight image is arc 1's line plus the one knob:
`UNAOS_TEGRA=1 UNAOS_TEGRA_EL0=1 UNAOS_WITNESS=1 UNAOS_ORINRENDER=1 UNAOS_DESKCASCADE=1
UNAOS_ORINRX=1 UNAOS_HOLOCRON=1 UNAOS_ORINCLICK=1 UNAOS_BSPTICK=1 UNAOS_BSPRUN=1 ./arroyo
esp-jetson` — its own boot, never folded into the render line while Peter's SMP D1–D5 ruling is
pending.
What this arc deliberately does not do: no AP EL1 drop (Candidate C), no `steal_ok` change
(F1 stays empty by design until C), no supervisor (Candidate A), no change to how many cores wake.


## ORIN-TICKDEFAULT — the tick and the preemptive terminus become the tegra DEFAULT

Landed orin 19 (executor TICKDEFAULT) on **Peter's "OK" of 2026-09-07** to the decision-list
question *"shall a stock Jetson build get a tick and preemption?"*. This section is the record of
what changed, what it costs, and what a flight has to show; §ORIN-BSPTICK and §ORIN-BSPRUN above
remain the record of the mechanisms themselves, which this arc does not touch.

### What a default Jetson build did until this flip

Exactly one EL1 interrupt in the whole life of the boot core, and then silence:

* the JM6 drop asm zeroes the timer condition — `msr cntp_ctl_el0, xzr`, `boot_tegra.rs:158`,
  reached ungated from `main.rs`'s `drop_to_el1` call;
* `timer::set_not_live()` immediately after it records that the reading `verify_live` took at EL2
  is now stale;
* the IRQEL-RT one-shot proof (`timer::el1_oneshot_proof`, `timer.rs:486`) re-arms CNTP for a
  single ~100 ms window and **disarms again on every path** at `timer.rs:532`;
* nothing re-arms it. `el1_bsptick_start` was the only post-drop re-arm in the tree and its call
  site was `#[cfg(feature = "bsptick")]`, erased by default;
* the terminus was the cooperative `run_capstone_boot_core(0)`, and preemption was off three
  independent ways over: no clock, no `timer_preempt` caller (`gic.rs`'s post-EOI arm is
  `all(tegra, bsprun)`-gated), and `timer_preempt`'s own `!SCHED_ACTIVE` early return.

Consequence: nothing periodic could be scheduled, nothing could sleep and wake, nothing
involuntarily yielded, and `arch::ticks()` was frozen from the drop onward.

**One correction worth keeping, because the shorter phrasing is wrong.** Only the TICK-DERIVED
clock froze. `arch::ms()` reads CNTVCT directly and `clock::monotonic()` reads CNTPCT directly, and
both stay legal at EL1 because the same drop asm sets `CNTHCTL_EL2.EL1PCTEN|EL1PCEN`.
`CNTP_CTL.ENABLE=0` stops the **comparator**, never the counter — so `clock::mono_ticks()`,
`logts` and the civil `unix_now()` anchor kept running throughout and still do. The load-bearing
consequence survives the correction; the phrase "frozen monotonic clock" does not.

### This is not new capability — it is making flown capability the default

Both knobs had already flown PASS on Orin silicon, individually and together, before the flip:

* `bsptick` — tick1, 2026-09-06 (orin 16): `arm=1 tick_lines=133 tmax=33000 el2=0 exceptions=0
  -> PASS`;
* both — render8, 2026-09-06 (orin 17): `orinbsprun_join=1 -> HOSTING`, `[bsprun] host core=0
  el=1 -> HOSTING`, `el0 first-run … eret to EL0 ACCEPTED`, with 718 s of ticks under the full
  desktop (`tmax=179500`).

See `orin-ledger.md` A21, and A6's 2026-09-07 correction. The flip therefore changes **which
polarity is default**, not what the code does when armed.

### The mechanism, and why this one

`bsptick` + `bsprun` are pushed into the feature list for tegra builds by the build scripts — the
**ORIN-SMP-DEFAULT (`tegrasmp` / `UNAOS_NOTEGRASMP`) precedent, verbatim in shape**: a default-on
line in `arroyo`'s knob mapping keyed on `UNAOS_TEGRA`, an idempotent force block in
`esp_jetson()` for the media path, and the explicit positive knobs left in place for back-compat.

**Not one line of `.rs` changed.** The eighteen `cfg` sites keep their predicates exactly as the
metal compiled them, so the flown source is the shipped source. The alternative — deleting the
gates — was rejected: it removes the way back to the baseline, it cannot be done line-neutrally
across four files (and `sched.rs:1746` sits above ~9200 `panic::Location`s), it would leave
`bsptick`/`bsprun` declared with no `cfg` site and red GATE-KNOB, and it would produce a source
tree the bench has never compiled.

### The three configurations, and the way back

| build | features | terminus | what it is |
|---|---|---|---|
| default tegra / `esp-jetson` | `bsptick,bsprun` | `run_bsp_tegra(0)` | tick + preemption — **new default** |
| `UNAOS_NOBSPRUN=1` | `bsptick` | `run_capstone_boot_core(0)` | tick only; the tick1-flown rung |
| `UNAOS_NOBSPTICK=1` | neither | `run_capstone_boot_core(0)` | the pre-flip image; **the byte-identity baseline** |

`UNAOS_NOBSPTICK` is dominant and has to be: `bsprun` without `bsptick` is a flag with no clock and
trips the `compile_error!` at `sched.rs:10465`, so dropping the tick must drop preemption with it.
That is the exact inverse of the `UNAOS_BSPRUN` mapping, which arms both. Where a positive and a
negative knob are both set the positive wins, matching `UNAOS_TEGRASMP` / `UNAOS_NOTEGRASMP`.

Both polarities stay type-checked **without a matrix edit**: the armed default's feature closure
*is* `arm-tegra-bsprun` (`arm-tegra`'s list verbatim + `bsptick,bsprun`), the EL0 cross that is the
flight image is `arm-tegra-bsprun-el0`, and `arm-tegra` itself remains the disarmed polarity that
`UNAOS_NOBSPTICK=1` still builds.

### Scope: tegra only, and structurally so

The Pi is untouched — `kernel8()` compiles from a **curated `K8_FEATS`** that never draws from
`$_feats`, and `arch/aarch64/boot.rs` (the Pi drop) contains no `cntp_ctl` write at all; the Pi's
`timer_preempt` arm is `baremetal`-gated and was already live. The QEMU-virt legs (`arm`,
`test-arm`) never set `UNAOS_TEGRA`, and x86 never sees an aarch64 feature. `unaos/builder`
needs no change: it never mapped `UNAOS_BSPTICK`/`UNAOS_BSPRUN` (they are aarch64-only), exactly as
it maps `UNAOS_TEGRASMP` for parity but not `UNAOS_NOTEGRASMP`.

### ⚠ What this flip costs, stated rather than waved through

**It ends the tegra knob-off byte-identity proof as a property of the DEFAULT build.** The
invariant is not destroyed — it moves to the opt-out: `UNAOS_NOBSPTICK=1 ./arroyo esp-jetson` is
what now reproduces the pre-flip image. Every recorded baseline that keyed on "the default jetson
image" instead of "the disarmed polarity" is stale by construction and must be re-derived against
the opt-out, starting with the objcopy sha256 pair recorded under §ORIN-BSPRUN above.

### ⚠ What a bench flight must show — the predicate

QEMU models no Tegra234, so the armed default is type-checked and reasoned, never QEMU-proven.
Nothing below has been observed on a default image; this is the predicate, not a result. It is
written to distinguish three outcomes that a careless read would conflate — **armed and
preempting**, **armed but idle**, and **the old tickless behaviour** — on a bare
`./arroyo esp-jetson` with no `UNAOS_BSPTICK` / `UNAOS_BSPRUN` in the command line:

1. **The build is the armed one.** `⚡ kernel features (jetson):` contains `bsptick` AND `bsprun`,
   and `strings kernel.elf` finds `[orinbsptick]` and `[orinbsprun]` — banner AND artifact, per the
   full-knob law.
2. **The tick is armed** — `[orinbsptick] arming PERIODIC CNTP at EL1 on cpu 0`.
3. **The tick is DELIVERED and ADVANCING**, which is the line that separates armed-and-ticking from
   armed-but-idle: `[orinbsptick] tick N taken at EL1 on cpu 0` for **at least two distinct N**.
   `bsptick_witness` emits at `n == 1` and then every `TICK_HZ`th tick, so the second emission is
   `tick 250`; a lone `tick 1` is indistinguishable from the one-shot's signature and must NOT be
   scored as a pass. `EL1`, not `EL2`, on every emission — an EL2 reading means `HCR_EL2.IMO`
   regressed, and the pattern deliberately matches any EL digit so a regressed line still lands in
   the table where a reader sees it.
4. **The terminus is the preemptive one** — `[orinbsprun] boot core 0 joins run() — SCHED_ACTIVE=true,
   mark_online(0)`, and `CAPSTONE COMPLETE` **absent** (it is printed by `capstone_body`, which only
   `run_capstone_boot_core` spawns; its presence on a default boot means the flip did not reach the
   image). Then `[bsprun] host core=0 el=1 -> HOSTING (online=0x3f el1cores=0x1)` — `el=1`, and
   `HOSTING` rather than `REFUSING`.
5. **Preemption actually DELIVERED, not merely became legal — the `load_witness_tick` train.** This
   is what separates "armed and preempting" from "armed but idle", and the reason is link-time:
   `load_witness_tick` (`sched.rs:8404`) has **exactly one** caller, `timer_preempt`
   (`sched.rs:5150`), which returns at its first line unless `SCHED_ACTIVE` — and `run_bsp_tegra` is
   the only thing on tegra that ever sets it. Before ORIN-BSPRUN these strings were not merely
   absent from the wire, they were **absent from the linked image**: `sched.rs:3312` records the
   `LC_ALL=C grep -a` over the linked `arm-tegra-el0` kernel that found no `[spread4] live`, because
   every caller was unreachable. Score two lines, and mind which is suppressible:
   * `[el0live] verdict=` — chained at `sched.rs:8414` **before** the change-suppression, so it
     prints on every window regardless of whether load moved. **This is the primary predicate**: an
     armed-but-idle machine still emits it, so its absence is a real failure rather than a quiet
     machine.
   * `[spread4] live c0=N/M` and `[prio] svc=` — chained at `:8418`/`:8419`, i.e. only when
     `load_witness_emit()` returned true (the packed per-core busy signature CHANGED). Expect them
     on a render8-shaped boot with the desktop, quarry and pulse live; their absence on a genuinely
     idle boot is not by itself a failure.

   ⚠ All of these are **cross-platform** strings the Pi prints constantly (tens of thousands of hits
   tree-wide, overwhelmingly Pi). Score a per-flight LINE RANGE of the Orin capture, never the
   shared `raw.log` — reading another board's preemption as this board's is the standing trap.
6. **An EL0 tenant is admitted and runs under it** — `[bsprun] el0 first-run … eret to EL0 ACCEPTED`,
   with the JD2 console still answering a keystroke and a click afterwards. Interactivity surviving
   quantum expiry is the point of the flip; a tenant accepted onto a wedged console is not a pass.
7. **Nothing regressed** — `exceptions=0`, `el2=0`, and zero hits of the `[wedge4]
   preempt-in-section` tripwire (`sched.rs:5157`), which lives inside `timer_preempt` and becomes
   reachable on tegra only under this configuration.
8. **The way back still works** — `UNAOS_NOBSPTICK=1 ./arroyo esp-jetson` produces an image whose
   objcopy sha256 matches the pre-flip default, and whose wire carries zero `[orinbsptick]` and zero
   `[orinbsprun]` lines and `CAPSTONE COMPLETE` present. Without this leg the flight proves the new
   default works but not that the baseline is still reachable.

**⚠ Lines that look like discriminators and are not.** `:: SCHED: load ::` does **not** distinguish
the preemptive terminus from the cooperative one: its emitter `load_witness_emit` has two callers,
`load_witness_tick` (from `timer_preempt`) and `load_witness_poll` (`sched.rs:8455`), and the poll
is called from **`run_capstone_boot_core` itself** at `sched.rs:10201` — the *old* default's drive
loop, at a CNTPCT-rate-limited ~1/s. A tickless boot prints the load train too, and `[pulse5]` /
`[spin1]` ride the same emit. That is precisely why (5) keys on `[spread4]`, which the poll path
does not chain, and not on the load line it sits beside.

### The instrument is now armed — ORIN-SPECARM (orin 20, 2026-09-07)

The paragraph that stood here said the instrument was **not** armed: `jetson-sync1.spec` carried the
`[orinbsptick]` rows as `PENDING`, and PENDING is not failable in `orin-specscore.py`
(`failable = d.kind in ("REQUIRE","COUNT","FORBID")`). That was true and it was worse than it read —
**nine** rows, not two, and the hole was measured rather than argued: a **real pre-flip TICKLESS Orin
flight** (`capture/line-acm0/orin.log:41451-46241` — zero `orinbsptick`, zero `orinbsprun`, the
cooperative terminus banner present) scored `PASS — 17/17 required witnesses, 0 forbidden hit(s)`,
exit 0, against the spec at `98213b7f`.

All nine are now failable, each with a per-rule provenance block at the row naming what it guards and
what mutation reds it, and `jetson-sync1-green.capture` gained the witnesses in the same commit:

| # | row | was | is |
|---|---|---|---|
| C1 | `[orinbsptick] arming PERIODIC CNTP` | PENDING | REQUIRE |
| C2 | `[orinbsptick] tick N taken` | PENDING | **COUNT 2** |
| C3 | `[orinbsprun] boot core N joins run()` | PENDING | REQUIRE |
| C4 | `running the full M4 CAPSTONE cooperatively` | OPTIONAL | FORBID |
| C5 | `dispatch is on_tick + post-EOI timer_preempt` | PENDING | REQUIRE |
| C6 | `dispatch is on_tick ONLY (no timer_preempt arm` | OPTIONAL | FORBID |
| C7 | `[spread4] live c0=N/M` | PENDING | REQUIRE |
| C8 | `[el0live] verdict=` | OPTIONAL | REQUIRE |
| C9 | `[prio] svc=` | OPTIONAL | REQUIRE |

**C2 is a `COUNT 2` and not a `REQUIRE`, which is predicate (3) made mechanical**: `bsptick_witness`
emits at `n == 1` and then every `TICK_HZ`-th tick, so a `REQUIRE` on the bare pattern would be
satisfied by a lone `tick 1` — the IRQEL-RT one-shot's signature, i.e. the old behaviour. `BSPTICK_COUNT`
is monotonic and boot-core-scoped, so two matched lines are two distinct N.

**The scored floor moves 17/17 → 24/24** (REQUIRE 17 → 23, COUNT 0 → 1, spec-declared FORBID 16 → 18;
spec-declared failable rules 33 → 42, or 45 counting mbench's three built-in default FORBIDs). The
spec-declared directive total is unchanged at 131 — nine rows changed kind, none was added. A reader
who sees 24/24 where 17/17 stood is looking at a bigger denominator, not a regression.

**`:269`'s alternation was deliberately NOT collapsed**, and the earlier instruction to collapse it is
withdrawn as unnecessary rather than wrong: with C3 a `REQUIRE` and C4 a `FORBID`, a boot that
satisfies `:269` through its `CAPSTONE COMPLETE` arm reds twice below, so the alternation is now
redundant rather than a hole. Narrowing it would be a second, unrelated rule change to the file's
"did this boot reach a terminus at all" anchor.

**What ORIN-SPECARM also had to correct in the predicate above**: the `[el0live]` bullet's *"chained
… before the change-suppression, so it prints on every window"* is right about the LOAD suppression
and silent about `el0live_tick`'s own liveness-shaped one (`sched.rs`), which does mute a healthy
unchanged window. It remains the primary predicate for a stronger reason: that guard is
`last_sig == sig && healthy`, and on the first window either the signature differs from the initial
zero (it carries the `healthy` bit, so a healthy first window packs 1) or `healthy` is false — both
arms print, so the FIRST window can never be suppressed and an armed board that takes even one
preemption emits it. And one thing the predicate leaves implicit that C7/C8/C9 now depend on: the
three witnesses have exactly **three** call sites in the tree, and on tegra only one of them can
exist. `load_accounting_witness` is `#[cfg(feature = "pi")]` and `pi`+`tegra` is a hard
`compile_error!`; `storm_census` is reached only from `shell.rs`'s `storm` verb, whose arm is
`#[cfg(any(all(baremetal, aarch64), x86_64))]` — deliberately *not* widened to `tegra_el0` with its
neighbours, because `storm` reaches into BCM2711 slot state and the baremetal-only FAT writer. So on
this board `load_witness_tick` is the only reachable emitter, and its only caller is `timer_preempt`.
⚠ Widening that shell arm to tegra would give these rows a second emitter and cost them their status
as pure preemption evidence; re-derive the spec's paragraph in the same commit that widens it.

**⚠ How to score predicate (8), the way-back leg, now that these rows are failable.** A
`UNAOS_NOBSPTICK=1 ./arroyo esp-jetson` capture is *supposed* to carry zero `[orinbsptick]`, zero
`[orinbsprun]` and `CAPSTONE COMPLETE` present, so replaying `jetson-sync1.spec` against it will red
C1-C9 by construction. **That red is the leg passing, not failing** — and it is what predicate (8)
asks for. Score the way-back leg by its own three facts (the objcopy sha256 matching the pre-flip
default, zero `[orinbsptick]`, `CAPSTONE COMPLETE` present), not by this spec's verdict; if a
scored run is wanted, `--accept-dead` names the rows in the command line where a reviewer can see
them, which is exactly why that exemption is a harness argument and not spec syntax. Do NOT soften
the rows to make the opt-out green: that would put the default boot back where ORIN-SPECARM found it.

`orin-specscore.py` now also prints a **FAILABILITY** line under every tally — how many of a spec's
rules can move the exit code and how many cannot — so this class of hole is visible on every run
rather than discoverable. It is reporting only; no scoring semantics changed.


## §ORIN-STKDEPTH — a boot-core stack DEPTH at the tegra terminus (`orinfurn`, DEFAULT OFF)

Landed 2026-08-28 in the TERMINUS fold (`405b21f6`, commit `81f304d2`). The section it argues
with is `docs/dev/OS/08_VIDEO/orin-desktop.md` §3.12 / §5.2; the instrument itself is a boot/HAL
measurement and is recorded here.

### What it measures, and the record it corrects

`orin-desktop.md` §5.2 gates the desktop cascade on `[u7stk]`/`[redzone]` stack evidence, and §3.12
recorded that requirement as *structurally unsatisfiable at the terminus*. That record is right
about `sched::stk_probe` and overstated about the machine, and the distinction is the whole of this
instrument.

`stk_probe` loads `SCHED[cpu].current` and returns early when it is null, which is every rung on
`tegra_early_stop`'s terminus line: the boot core has not entered `run_capstone_boot_core` and owns
no `Task`. Everything it reports (`base`, `len`) is derived from `task.stack`, so it is not
adaptable to this seam. The SP itself needs none of that — it is three instructions, and the same
read already exists twice in tree (`arch/aarch64/mmu_tegra.rs`'s pre-switch PC/SP check;
`stk_probe`'s own first statement).

ORIN-STKDEPTH takes two SP reads on one descending frame chain and subtracts them:

* the **anchor**, `tegra_stk_anchor()`, appended to `kernel_main`'s `bootpace::record("entry")`
  statement — `main.rs:88`, the earliest stable point on the chain;
* the **seam** read, inside `tegra_desk_furn` beside its unconditional `[deskfurn] arm` line —
  `main.rs:7896-7899`.

The difference is the number of bytes of boot-core stack the chain
`kernel_main -> tegra_early_stop -> tegra_desk_furn` has consumed at that instant. No linker
symbol, no `Task`, no poison fill, no memory map.

The anchor helper is `#[inline(always)]` (`main.rs:8082-8094`) and that is load-bearing rather than
cosmetic: the read must land in `kernel_main`'s own frame, not a callee's. Were it ever out-of-lined
the anchor would sit one leaf frame lower and the number would shrink — so the published depth is a
**floor with respect to its anchor** and cannot overstate consumption.

### Wire format

```
[stkdepth] depth-consumed=<n> bytes anchor-sp=<hex> seam-sp=<hex> at=orinfurn-arm chain=kernel_main->tegra_early_stop->tegra_desk_furn -> DEPTH-CONSUMED
[stkdepth] DEPTH-UNAVAILABLE anchor-sp=<hex> seam-sp=<hex> at=orinfurn-arm reason=<anchor-never-ran | anchor-below-seam>
```

`main.rs:7900-7912`. **Fails closed:** the guard is `stk_anchor != 0 && stk_anchor >= stk_here`, so
an anchor that never ran (zero) or a pair that is not on one descending chain prints
`DEPTH-UNAVAILABLE` with the reason named, never a number derived from a null.

### ⚠ DEPTH CONSUMED IS NOT HEADROOM, and no headroom number is derivable in-kernel today

Stated in the code comment, in the tail block (`main.rs:8028-8080`) and **on the wire**, so a
capture cannot be read as clearing §5.2 by itself. Three independent reasons, each verified in this
tree:

> SUPERSEDED (STACKGUARDPAGE, LEDGER SR10306): `_start` puts the Orin's and virt's boot core on a 512 KiB stack of the
> kernel's own (`arch/aarch64/stackguard.rs` `BOOT_STACK`), and `[stkdepth]` prints the room left as `left=`.

1. **The Orin boot stack is the firmware's and is never switched.** The JM6 drop in
   `arch/aarch64/boot_tegra.rs` does `mov x0, sp; msr sp_el1, x0` precisely so SP is continuous
   across EL2 → EL1 — which is also what makes the two reads subtractable at all.
   `arch/aarch64/mmu_tegra.rs` states the same in its EL1-twin argument.
2. **No `__stack_top` is linked into the jetson image.** `unaos/aarch64-unaos.json` names no linker
   script — its `pre-link-args` carry only `--fix-cortex-a53-843419` — so no such symbol exists on
   this link and no `extern` could resolve to one. ⚠ **The symbol DOES appear in Rust source in this
   tree**, at `main.rs:51-52` inside the `global_asm!` whose `_start` sets SP from it, and
   `crates/kernel/pi-baremetal.ld` defines it. That block is
   `#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]` — the Pi's bare-metal link, which
   the Orin never takes, and no tegra leg carries `baremetal`. Do not restate this as "the symbol
   appears nowhere in the tree"; that overstatement has already been corrected once.
3. **The one runtime description of the region is gone before anything could ask.** The UEFI
   `MemoryRegion` slice that would say how far the firmware stack extends is consumed with
   `boot_info` by `arch::memory::init` on `tegra_early_stop`'s heap line, long before the terminus.

So the instrument publishes a depth and prints `DEPTH-UNAVAILABLE` for the other half. A depth is a
measurement; a headroom would be a guess wearing a measurement's clothes. Closing the headroom half
needs one of: a linker script for the aarch64 kernel target, the `MemoryRegion` slice retained past
`memory::init`, or the cascade moved off the boot stack. All three are real arcs; none is a comment
change.

### Gating and verification status

Every item is `#[cfg(all(target_arch = "aarch64", feature = "orinfurn"))]`-erased. The call site is
a line-neutral append to an existing `kernel_main` statement; the statics and helper are `main.rs`'s
last block with nothing below to renumber; the seam's added lines sit inside `tegra_desk_furn`,
itself the file's last item. The knob-off jetson image's panic `Location` records are therefore
untouched.

Verified at `81f304d2` (fold `405b21f6`), build and artifact only:

* `./arroyo check` green both arches;
* `[stkdepth] depth-consumed=` and `[stkdepth] DEPTH-UNAVAILABLE` each one-hit in the
  `arm-tegra-furn` `kernel.elf` (`LC_ALL=C grep -a -o`). The leg is `arroyo:3226`.

⚠ **UNFLOWN — no depth number exists.** No Orin has booted an `orinfurn` image that reached the
seam; the two 2026-08-26 desk flights died 96 source lines earlier (`orin-desktop.md` §3.12.1).
Every claim above is a source and artifact reading. The depth itself has never been measured on
hardware, and the `DEPTH-UNAVAILABLE` arm has never been observed firing either.

⚠ And see `orin-desktop.md` §3.13: **no check leg in this tree can score tegra behaviour.**
`arm-tegra-furn` going green means this instrument compiles, not that it prints anything. The
mitigation is SPECGATE (fold `0ea79938`, 2026-08-28), which scores a metal CAPTURE instead:
`unaos/scripts/specs/jetson-sync1.spec:1571-1572` carries
`PENDING \[stkdepth\] depth-consumed=[0-9]+ bytes` beside
`FORBID \[stkdepth\] DEPTH-UNAVAILABLE`, read as a pair with the `[deskfurn] arm` PENDING at
`:1565` so "did not fire" is distinguishable from "was not armed". Two notes the spec makes and
this section endorses:

* **The instrument cannot come up short on CONFIGURATION.** The anchor and the seam read share one
  `#[cfg(all(target_arch = "aarch64", feature = "orinfurn"))]`, so there is no image in which the
  reader is compiled and the anchor is not. `DEPTH-UNAVAILABLE` therefore always means something
  happened, never that something was missing from the build — which is why this family gets a
  FORBID where the other three get weaker rows.
* **The `depth-consumed=` pattern deliberately stops at `bytes`** and never reaches `anchor-sp=` /
  `seam-sp=`, because §ORIN-RAS-ADDR forbids keying any spec row on an ADDR value. The depth is the
  measurement; the two addresses are context for a human reading the quoted line.

⚠ If a future arc legitimately switches stacks between `kernel_main` and the seam, the
`reason=anchor-below-seam` arm will red while the instrument is telling the truth. The right
response then is to RETIRE the row, because the depth number it guards would have become
meaningless at the same moment.


## §ORIN-SUPSTATE — the console-surface state lift + role split (SMP-redesign Candidate A, arc 1; `supstate`, DEFAULT OFF)

### The defect this arc addresses

F2 of the SMP-redesign record (Peter's 2026-08-25 ruling: highest performance; B approved and in
flight, A approved contingent on B — this arc is A's B-independent half): the whole interactive
surface is ONE task on ONE core, and its entire state — `Screen`, `TargetPal`, `Console` — lives on
`jd2_console_pump`'s own stack (`main.rs` phase 2). When that task dies the state is unreachable
even in principle; `display_tegra.rs`'s census doc records in the tree's own words that nothing
inherits a dead task's singleton roles. This arc is the OWNERSHIP half of the fix: state that
outlives its holder, and named roles a future supervisor can supervise. It is NOT the supervisor —
arc 2's reap/restart needs Candidate B's clock (a watchdog on core 0 today cannot fire; "A alone is
not deliverable; A-on-B is").

### What the knob changes (UNAOS_SUPSTATE=1 → feature `supstate`, implies `tegra`)

* **The lift.** Phase 2 builds `Screen`/`Console` exactly as JD2/JD4 always did (same construction
  order, same serial lines, single `:: UI1:` metrics print), then INSTALLS them into a module-owned
  handle — `display_tegra.rs::SupSurface` behind `SUP_SURFACE`, the `ORINWM1_STORE` mould — via
  `sup_install` (witness: `[supstate] lift gen=1 … -> ADOPTABLE`). Every later access goes through
  `sup_with_surface`. `TargetPal` is a VIEW (`pub surface: &mut Screen`) and is reconstructed per
  lock scope through its public field, never through `TargetPal::new` (which would re-print UI1 per
  frame).
* **The split.** The pump's roles become three task identities, ALL STILL PINNED TO CORE 0 —
  ownership changes, placement and scheduling do not:
  * **input source** — the existing `jd2-console` task: xHCI poll, PAL drain, pointer coalescing,
    `Event::Button` → `orin_click` routing, the ~250 ms sweep cadence (VUGRAS + the `[orinclick]`
    census — the census stays authored by the routing task, which is the property that makes it
    trustworthy);
  * **dispatcher** — `jd2-dispatch`: pops keys from the module-owned key queue, prints the
    `:: tegra: JD2 — KEY … ::` echo, runs `handle_key` → `shell::dispatch_command` under the
    surface lock;
  * **presenter** — `jd2-present`: drains the frame board (coalesced pointer motion + key-repaint
    marks), owns the save-under cursor composite and every `pal.render()` (the flush to glass),
    and the cursor auto-hide erase.
  Witness: `[supstate] roles input=jd2-console presenter=jd2-present dispatcher=jd2-dispatch …`.
* **Lock discipline.** `SUP_SURFACE` is strictly OUTERMOST (SURFACE → WRITER → TABLE, acyclic by
  construction: nothing that holds WRITER or TABLE ever takes SURFACE); beneath it the existing
  WRITER-before-TABLE sequential-never-nested rule is unchanged. Core 0 has no preemption (F4), so
  every acquisition in the module is `try_lock` + `yield_now` — a bare `lock()` spin against a
  holder that yielded (the dispatcher across a full-screen command) would be a livelock. Role
  queues (`SUP_KEYQ`, cap 64 = the PAL ring's depth; `SUP_FRAMES`, a fixed-size coalescing board)
  are leaf locks never held across a yield.

### Knob-on observable deltas, stated (the role-split honesty list)

Knob-off there are none (byte-identity below). Knob-on, on the serial wire:

1. `[orinclick]` census and VUGRAS idle-sweep lines CONTINUE during a foreground command (today the
   monolithic pump is blocked inside `handle_key`, so they pause). This is the census becoming what
   it claims to be — the routing task's own liveness — and is strictly more honest; the
   IDLE-NO-CLICKS / dead-pump distinction is unchanged.
2. A census or JD20 pointer line can interleave between a key's arrival and its
   `:: tegra: JD2 — KEY … ::` echo (the echo now prints from the dispatcher). Per-key ordering
   echo → command output is preserved (single sequential dispatcher), so the
   `awk '/:: tegra: JD2 —/'` transcript reconstruction is unaffected.
3. Two `[supstate]` witness lines at phase-2 entry.
4. A key frame and a pointer frame that shared one present may now present as two (panel timing
   only; damage-tracked flush, no serial trace).
5. One race window, disclosed: a keystroke popped by the input source in the same ~250 µs pass in
   which the dispatcher marks `SCREEN_APP_ACTIVE` goes to the shell after the command returns
   rather than to the command's own pump — today's typed-ahead semantics, but the window is now one
   input pass instead of zero. Human-rate keys; benign.
6. **The JD2/JD4 takeover literals now name their site (ORINPATH, `a4b1b338`, 2026-08-28).** Both
   copies print `path=jd2-supstate-phase2` here (`main.rs:7565-7574`) against
   `path=jd2-console-pump` in the legacy phase 2 (`main.rs:2889-2898`). ⚠ **This deliberately breaks
   the "reads identically knob-on vs knob-off" property** stated as this arc's behavioural falsifier
   below, and the break is the point: being unable to tell the two transcripts apart was never
   evidence that they were equivalent, it was the absence of evidence either way. The token is
   deliberately longer than 8 bytes — a shorter witness mark can be LLVM-immediate-encoded and never
   reach `.rodata`, defeating the artifact-grep law this tree runs on — and is placed AFTER
   `console OWNS the panel` so `scripts/specs/jetson-sync1.spec` and `jetson-jd5.spec`'s
   `REQUIRE JD4.*console OWNS the panel` still matches. See `orin-desktop.md` §3.13.
7. **The ORIN-RASTGLASS latch and census, restored to this copy (`e1bb9b49`, 2026-08-28).** On a
   `rast` image `[orinrast] census` lines now continue past the phase-1 boundary
   (`main.rs:7657`) and `console-owns=1` appears from the phase-2 boundary (`main.rs:7550`).
   Knob-on captures taken before that commit scored a healthy boot `RAST-PAINTED-OVERWRITTEN`;
   see `orin-desktop.md` §3.13 for the defect.

While `SCREEN_APP_ACTIVE` is set the input source leaves the PAL queue alone (GUI-CLICK-2's
contract: the command's own `pump_and_poll` is the consumer), and it keeps polling the xHCI —
`drivers::xhci::claim()` is try-based on both sides, so the two pollers cannot deadlock.

### Gating and verification status

Sites: `display_tegra.rs` tail (`SupSurface`/`sup_install`/`sup_with_surface`, the key queue and
frame board, all `#[cfg(feature = "supstate")]`), `main.rs` tail (`jd2_supstate_phase2` — the
input-source loop — plus `jd2_supstate_presenter`/`jd2_supstate_dispatcher`), and ONE statement
appended to `jd2_console_pump`'s phase-1 boundary line (the Location-shift convention: zero source
lines added before any panic Location in either file). Armed polarity type-checked by the
`arm-tegra-supstate` matrix leg (`arm-tegra` verbatim + `supstate`, the smpmark/bsptick shape —
deliberately WITHOUT `orinclick`, proving the lift does not depend on the instrument; the cross
rides `UNAOS_SUPSTATE=1 UNAOS_ORINCLICK=1 ./arroyo check`).

Verified 2026-08-25 at exec-supstate (QEMU/build only — **not yet flown on metal**):

* `UNAOS_TEGRA=1 ./arroyo check` green, **27 legs as of this arc** (`kernel cfg coverage OK (27 legs)`; this arc
  +1 board leg, `arm-tegra-supstate`, which passed), userspace x86_64 (4 crates) + aarch64
  (5 crates) + midden_core host tests all green, exit 0;
* knob-off byte-identity **measured** at the loadable-image level: `./arroyo esp-jetson` built
  knob-off, no environment overrides, in a worktree at baseline `00124d1b` and in this arc's tree
  (M1+M2 applied) — `llvm-objcopy -O binary target/aarch64_esp/kernel.elf` sha256
  `c3ae5a49ed2427fd1bf4d0daf95307cb2cbad2929bc31c72b45287dcaf980518` **both sides**, `cmp` clean,
  zero `supstate`/`jd2-present`/`jd2-dispatch` strings. This reproduces the seat's stated base
  flat exactly. The `.elf` files differ (`.strtab`-class, non-loaded — the JB11/conwin note);
  compare the binary image, not the `.elf`.
* **A false reading en route, disclosed** (it is baked into the M1/M2 commit messages and is
  corrected here): the M1-commit "byte-identity `179a92d2…` GREEN" claim was VACUOUS — the two
  builds it compared had both DIED early (a `CARGO_TARGET_DIR` override broke the EL0-program
  sub-builds' per-crate paths under `set -e`) and the compared file, `unaos/build/esp/kernel.elf`,
  is a GIT-TRACKED prebuilt artifact, identical in any two checkouts of the same commit by
  construction. Lesson, the SERWIT shape: a byte-identity gate must first prove its artifact was
  PRODUCED BY THE BUILD UNDER TEST (check the tool's own completion banner — `esp_jetson` prints
  the staged path — and never hash a path `git ls-files` claims).
* armed image (`UNAOS_SUPSTATE=1 ./arroyo esp-jetson`, flat sha256 `989f5f48…`): differs from
  baseline as it must, carries BOTH `[supstate]` witness format strings (`strings`-proven; zero
  knob-off), and is REACHABLE by disassembly, not merely linked: `jd2_console_pump` (0x5d0e0)
  carries `bl <jd2_supstate_phase2>` at 0x5d258, and phase2's body carries
  `bl <display_tegra::sup_install>` plus two `bl <sched::spawn>` (the presenter and dispatcher
  spawns); `jd2_supstate_presenter` and `jd2_supstate_dispatcher` are present as task entries;
* `UNAOS_SUPSTATE=1 ./arroyo check` green (27 legs, as of this arc) and the
  `UNAOS_SUPSTATE=1 UNAOS_ORINCLICK=1` cross green (27 legs, as of this arc) — the armed polarity and the

**MATRIX SIZE — CURRENT, and why every per-arc figure above disagrees with it.** After the orin-7
fold batch (`ORIN-BSPRUN` + `ORIN-SUPSTATE` + `GA10B-PROBE1`, plus the `arm-tegra-conwin-tenant`
rename at `dbda97fa`) `UNAOS_TEGRA=1 ./arroyo check` reports **31 legs = 22 board (20 `arm-*` +
2 `x86-*`) + 9 x86 pairwise-mix**. The per-arc numbers above are NOT wrong — each was measured on
a branch carrying only its own new leg, and each is a true record of that arc's gate. They are
qualified "as of this arc" rather than rewritten, because a gate ledger that is edited to match
today cannot be used to audit yesterday. **Read the live count from `./arroyo check`'s own output,
never from this file.**
  armed+instrument cross both compile everywhere;
* `./arroyo test-arm` green, `MISSION SUCCESS`, and the arm serial log carries ZERO
  `supstate`/`orinclick`/`jd2` lines (awk over `target/serial-arm.log` — correctly absent on the
  default virt image);
* `./arroyo test` green on re-run and green at baseline; the FIRST arc-tree run failed on
  `[ptrdead] backlog … order=false -> FAIL` (serial.log:897) — an x86 pointer-channel ordering
  witness in code this arc does not compile on x86 at all (every site is `aarch64`+`tegra`+
  `supstate` gated and the knob-off image is byte-identical). Verdict: a FLAKY x86 instrument,
  pre-existing — reported to the seat for relay to the rmbp track rather than papered over. The
  three runs (arc-fail, arc-pass, base-pass) are the evidence; nothing in this arc can reach that
  code path.

What the metal flight must additionally show for the SPLIT (beyond the M-1 lift lines): the
`[supstate] roles` line naming all three identities, keystroke echo + command output through the
dispatcher, cursor motion through the presenter, and the `[orinclick]` census continuing on the
input source's cadence — including DURING a foreground command, which is delta 1 of the honesty
list above and the one place a knob-on capture must differ.

What the metal flight must show: the `[supstate] lift` and `[supstate] roles` lines at phase-2
entry, then a JD2 interactive session and an `[orinclick]` census transcript that read identically
to a knob-off boot apart from the deltas enumerated above. ⚠ **AMENDED 2026-08-28:** the
"read identically" half is retired as a falsifier — ORINPATH (delta 6) makes the two transcripts
differ on purpose at the JD2/JD4 takeover lines, and the correct knob-on reading is now
`path=jd2-supstate-phase2` present with `path=jd2-console-pump` absent. What this arc deliberately does not do:
no supervisor, no reap, no restart, no heartbeat records (arc 2, gated on B's clock); no EL
changes, no core wakes, no `steal_ok`, no migration — a role still dies on the core it lived on;
the lift's whole point is that its STATE no longer dies with it.


## ORIN-INPUT — why HID never reached an EL0 tenant on the Orin, and the pump that fixes it

The Jetson bench asked why a tenant that polls `SYS_INPUT_POLL` every frame received **zero events
across 300 frames** on a board with live USB HID, and why almost every census line read `focus=0x0`.
Traced end to end on `hw-jetson`: the EL0 input chain is entirely present on a `tegra_el0` image, and
the loss is in the **two hops that feed it**, both of which are Pi-only code.

**Nothing in this section has been on hardware.** It is a source trace plus a compile- and
artifact-verified instrument.

### The chain, hop by hop (aarch64, `tegra_el0`)

| # | Hop | Where | On the Orin |
|---|-----|-------|-------------|
| 1 | Tegra XUSB attach + HID enumeration | `arch/aarch64/xusb_tegra.rs::jb2b_attach` | present |
| 2 | Transfer-event drain + HID decode | `drivers/xhci/mod.rs::poll_events` | present |
| 3 | Decoded edge -> kernel queue | `drivers/xhci/mod.rs` `push_event(Event::Key/KeyUp)` | present |
| 4 | Queue drain | `pal.rs::next_event` / `pal.rs::pump_and_poll` | present |
| 5 | **Independent HID pump task** | `main.rs::usb_pump` | **ABSENT — `cfg(baremetal)`** |
| 6 | **Router: queue -> per-process ring** | `main.rs::route_input_to_active_el0` | **ABSENT — `cfg(baremetal)`** |
| 7 | **Router call site** | `main.rs::pump_usb_into_gui` | **ABSENT — `cfg(baremetal)`** |
| 8 | Router seam | `arch/aarch64/syscall.rs::user_input_enqueue` | present |
| 9 | Focus registration | `arch/aarch64/syscall.rs::user_input_set_active`, called by `run_user_image` | present |
| 10 | Per-process input ring | `arch/aarch64/syscall.rs`, ELF-5 block | present |
| 11 | `SYS_INPUT_POLL` dispatch + handler | `arch/aarch64/syscall.rs` (SVC table) | present |
| 12 | EL0 slot creation | `arch/aarch64/sched.rs::spawn_user_slot` | present |

`pub mod syscall` is gated `any(feature = "baremetal", feature = "tegra_el0")`, so hops 8-12 are real on
any `tegra_el0` image. Hops 5-7 are not: they are `cfg(all(target_arch = "aarch64", feature =
"baremetal"))`, and `baremetal = ["pi"]` while `pi` + `tegra` is a `compile_error!`. A tegra image can
therefore never carry them.

### The two breaks, ranked

**Break 1 — nothing pumps the controller while a tenant runs (primary).** The Pi drains xHCI from a
dedicated `usb_pump` task at ~4 ms, independent of the shell. The Orin has no such task; its **only** HID
pump is the drain inside `main.rs::jd2_console_pump`, and that task is **parked** inside `handle_key` ->
`dispatch_command` -> `run_user_image` for the tenant's entire life. `run_user_image`'s wait loop was
`super::sched::yield_now()` and nothing else. Across a whole run, **zero `poll_events()` calls happen**:
no HID report is harvested and `pal::EVENT_QUEUE` stays empty. There is nothing for any router to route.

**Break 2 — nothing routes keystrokes on tegra.** `route_input_to_active_el0` and its sole caller
`pump_usb_into_gui` are `baremetal`-gated too. On tegra `jd2_console_pump` feeds every `Event::Key`
straight through `handle_key` **regardless of focus** — `arch/aarch64/display_tegra.rs` states this in
its own words beside `orin_click`, having verified it rather than assumed it. So even a harvested
keystroke goes to the shell, never to the tenant's ring.

### `focus=0x0` is a symptom of Break 1, not a focus bug

`run_user_image` does grant focus (`user_input_set_active(asid)`) for the whole run. But the
`[orinclick]` and `[orintenant]` censuses are emitted **from `jd2_console_pump`'s own ~10 s sweep** — the
same task Break 1 parks — so **no census line can be emitted while a tenant holds focus**. A capture in
which nearly every census line reads `focus=0x0` is exactly what Break 1 predicts: the census only ever
samples the intervals when no tenant is running. It corroborates the parked pump rather than indicting
focus assignment, which works.

### What landed (`UNAOS_ORININPUT=1`)

One pump pass driven from `run_user_image`'s wait loop — the one context that runs for exactly as long
as the tenant does. Claim the controller, `poll_events()` to harvest and re-arm the HID rings, then drain
`pal::EVENT_QUEUE` through the **same** `user_input_enqueue` seam the Pi router uses. No second seam and
no bypass, so the compositor's TAB interception and click routing, the ring's drop-newest contract, and
the `[uvug8]` takeover heartbeat all behave exactly as on the Pi. With no EL0 owner the pump harvests but
drains nothing, leaving the queue for the console — the tegra twin of the Pi router's rule.

Implementation: `arch/aarch64/xusb_tegra.rs` (`oi_pump` / `oi_reset` / `oi_rollup`) plus three call sites
in `arch/aarch64/syscall.rs::run_user_image`.

```
[orininput] live  rollup passes=N nofocus=N decoded=N deliverable=N routed=N dropped=N focus=0xN :: <verdict> ::
[orininput] final rollup passes=N nofocus=N decoded=N deliverable=N routed=N dropped=N focus=0xN :: <verdict> ::
```

Verdicts: `DELIVERED` / `ROUTER-DROP` / `QUEUE-INERT` / `NO-HID` / `NO-FOCUS` / `NEVER-RAN`. The
load-bearing field is **`passes`**: it separates "the pump ran and the wire was quiet" (`NO-HID` — break
upstream of `pal::EVENT_QUEUE`: enumeration, interrupt-IN re-arm, or SMMU-dropped DMA) from "the pump
never ran" (`NEVER-RAN`). The `final` line is emitted unconditionally at the end of every run, so a run
that delivered nothing says so rather than printing nothing.

### Scope — what this deliberately does NOT fix

Break 2 is **neutralised only for the duration of a `run`**, because the thief (`jd2_console_pump`) is
parked exactly then. A `bg`-launched windowed tenant that holds focus while the shell runs is still
robbed of its keystrokes. The obvious fix — gate `jd2_console_pump` on `user_input_active() != 0` — is
**wrong** and must not be applied casually: with `pidesk` OFF, `USER_INPUT_ACTIVE` can hold the
`wm::KERNEL_OWNER_DESKTOP` pseudo-ASID (see `display_tegra.rs`'s note beside `orin_click`), and routing
keys into a pseudo-ASID ring would lock the operator out of the shell with no way back. That belongs with
the `pidesk` rung that owns the pseudo-ASID question.

### Gates

`orininput` implies `tegra_el0`. Default OFF => the pump, its statics and all three call sites vanish;
the jetson media and the Pi `kernel8.img` are both byte-identical to baseline. Verified:

* `arm-tegra-tenant` + `orininput` — green.
* `arm-tegra-tenant` knob off — green.
* `arm-tegra` (shipped default jetson, no `tegra_el0`) — green.
* Armed `esp-jetson` artifact: every verdict string present in `kernel.elf`
  (`LC_ALL=C grep -a -o`, never `strings`).
* Disarmed `esp-jetson` (`tegra_el0` aboard, `orininput` off): **zero** matches for `orininput`,
  `rollup passes=`, `NEVER-RAN`, `ROUTER-DROP`, `QUEUE-INERT` — the strings are absent from the image,
  not merely unreached.

## VIRTPREEMPT — EL1 timer preemption on the QEMU `virt` target (`UNAOS_VIRT_TICK`)

The half [§JV1](#jv1--el0-on-the-qemu-virt-target-unaos_virt_el0) named and deferred. JV1's own header
states the parked work exactly:

> COOPERATIVE, exactly as the JC3 drop leaves things … the drop disables the physical timer,
> `SCHED_ACTIVE` stays false, and the shared `__vec_irq` stub still banks EL2 state (`irq_el!()` == "2")
> … EL1 timer preemption on virt needs an EL1-non-banking `__vec_irq` and is a SEPARATE arc.

Arm with `UNAOS_GICV3=1 UNAOS_VIRT_EL0=1 UNAOS_VIRT_TICK=1 ./arroyo test-arm 60`. The feature is
`virt_tick`, and it implies `virt_el0`.

### 1. The measurement: does `__vec_irq` bank EL1 today?

No. `exceptions.rs` selects the IRQ stub's bank/unbank sequence at **compile** time off `tegra`:

```rust
#[cfg(all(not(feature = "tegra"), feature = "baremetal"))]      irq_bank! => "mrs x0, ELR_EL1 / mrs x1, SPSR_EL1"
#[cfg(all(not(feature = "tegra"), not(feature = "baremetal")))] irq_bank! => "mrs x0, ELR_EL2 / mrs x1, SPSR_EL2"
#[cfg(feature = "tegra")]                                       irq_bank! => runtime CurrentEL branch
```

A `virt` build is `not(tegra), not(baremetal)`, so it takes the **second** arm. `mrs x0, ELR_EL2`
executed at EL1 is UNDEFINED: it traps as a synchronous exception into `__vec_sync`, which logs and
halts. That is the blocker, and it is the reason `boot_virt::drop_to_el1`'s asm ends with
`msr cntp_ctl_el0, xzr` — its own module comment says so in as many words.

Two independent corroborations that the diagnosis is the whole of it: `__vec_sync` already carries the
runtime `CurrentEL` test (`mrs x2, CurrentEL / cmp x2, #0x8 / b.eq 2f`) for the identical reason, and
`tegra` has run that same three-instruction test in `__vec_irq` since `0a60e260`, with IRQEL-RT proving
it live at EL1 on Orin metal.

**The minimal change is therefore a gate widening, not a rewrite.** `virt_tick` joins the tegra arm:

```rust
#[cfg(all(not(feature = "tegra"), not(feature = "virt_tick"), feature = "baremetal"))]      … _EL1
#[cfg(all(not(feature = "tegra"), not(feature = "virt_tick"), not(feature = "baremetal")))] … _EL2
#[cfg(any(feature = "tegra", feature = "virt_tick"))]                                       … runtime CurrentEL
```

Not one byte of new assembly exists in this arc. The three arms stay mutually exclusive and exhaustive,
and the comment above them is kept line-neutral (6 lines in, 6 out) because `exceptions::install`'s
`assert!`/`panic!` sit below it and this file compiles into the knob-off `kernel8.img`.

`boot_virt.rs` is **not touched**. The drop still disarms CNTP; `timer::virt_tick_start` re-arms it from
EL1 afterwards — the JM6 / ORIN-BSPTICK pairing, made legal by the same drop's
`CNTHCTL_EL2.EL1PCTEN|EL1PCEN` (`orr x0, x0, #0x3`) and `HCR_EL2 = 1<<31` with IMO/FMO/AMO clear.

### 2. What the arc changes

| File | Change | Shape |
|---|---|---|
| `exceptions.rs` | `irq_bank!`/`irq_unbank!` gates; the stale "(tegra/virt run cooperatively)" note on the M6e counter corrected | line-neutral, in place |
| `timer.rs` | `virt_tick_start()` + `virttick_witness()` + `virt_tick_count()`; witness call folded onto `on_tick`'s existing tail line | tail append + 1 line-neutral fold |
| `gic.rs` | the `handle_irq_v3` post-EOI preempt arm: `all(tegra,bsprun)` → `any(all(tegra,bsprun), virt_tick)` | line-neutral, in place |
| `sched.rs` | `SCHED_ACTIVE` + the proof (`vp-spinA`/`vp-spinB`/`vp-judge`); arm folded onto the existing `SCHED_GO` line | tail append + 1 line-neutral fold |
| `syscall.rs` | `el0_spin_done()` accessor over the existing `EL0_SPIN_DONE` | tail append |
| `main.rs` | `virt_tick_start()` and the `el0-spin` `spawn_user` folded onto existing lines | line-neutral |

GIC state is **not** re-programmed at EL1: `gic::init_cpu_interface_v3` set ICC_SRE_EL2.SRE,
ICC_SRE_EL1.SRE, ICC_PMR_EL1=0xFF, ICC_CTLR_EL1.EOImode=0 and ICC_IGRPEN1_EL1=1 at EL2, and in the
non-VHE physical interface those ICC_*_EL1 registers are not EL-banked, so EL1 inherits a live Group-1
interface. `smp_virt.rs`'s ORIN-EL1AP comment already depends on exactly this property.

### 3. Why the terminus is kept, unlike ORIN-BSPRUN

ORIN-BSPRUN swaps `run_capstone_boot_core(0)` for `run_bsp_tegra(0)` and states its price: "an armed
boot spawns NO CAPSTONE … and skips the cooperative terminus's baseline emits". On `virt` that price is
unpayable — CAPSTONE and the JV1 EL0 round-trip *are* the regression this gate protects.

It is also unnecessary. `dispatch_next`'s tail already handles a task that comes back READY —
*"READY (yielded or preempted): re-enqueue at its BASE priority level"* — and `timer_preempt` switches
to `SCHED[cpu].scheduler_sp`, the SP `dispatch_next` published on its way in. A preempt therefore returns
the drive loop to precisely where a cooperative `yield_now` returns it. **The cooperative loop and the
preemptive loop are the same loop; only `SCHED_ACTIVE` differs.** So the arm is folded onto the existing
`SCHED_GO.store(...)` line: after every cooperative witness (`priority_aging_witness`, `prio_mix_witness`,
`parked_display_witness`, `sched_bal_witness`) and after `spawn("capstone", …)`, before the loop.

`mark_online(0)` is deliberately **not** called. The three `virt` EL2 secondaries sit in `run()`, and
`try_steal` skips any core whose `ONLINE_MASK` bit is clear — cpu 0's is, so the proof below is
single-core by construction and the interleave it measures means something.

### 4. The proof, and why it is a proof

Three kernel tasks on the boot core, all `PRIO_NORMAL`, **none of which ever calls `yield_now`,
`sleep_ticks`, or any blocking primitive**:

* `vp-spinA` / `vp-spinB` — each spins for a fixed 500 ms **wall-clock** window (CNTPCT, which advances
  whether or not any interrupt is ever delivered), doing `VP_LAST.swap(my_id)` on every pass and counting
  a **handover** whenever the previous occupant was the other spinner.
* `vp-judge` — spawned third, also non-yielding; waits for both spinners and for the EL0 spinner, then
  prints one self-checking line.

**The discriminator is the handover count, not the loop counts.** Under a purely cooperative dispatcher
the schedule is forced: A is dispatched, runs its whole window without ever returning to the scheduler,
exits; then B; then the judge. `VP_ALT` therefore reads **exactly 2** — one for A's first swap over the
initial zero, one for B's first swap over A — and it can read nothing else, because a handover requires a
switch and cooperation offers none. Every count above 2 is an involuntary switch only the timer can have
caused. The PASS floor is 6 (four real handovers) so no single stray switch decides the verdict; at
`QUANTUM_TICKS = 3` and 250 Hz the measured value is two orders of magnitude clear of it.

**It is bounded in both directions**, which is what a gate needs: the windows are wall-clock, so the
*failure* mode (no tick ever delivered) is not a hang — the spinners still finish, the judge still runs,
and it prints FAIL carrying `alternations=2`, the cooperative signature. A proof whose negative outcome
is a timeout tells a capture nothing.

**The EL0 half** is `el0-spin` (`__user_prog_spin`, the M6e register-only spinner), spawned by
`virt_el0_start_maybe` under `virt_tick` and preempted through the 0x480 lower-EL vector — the same
now-runtime-banked `__vec_irq`, which banks SP_EL0 unconditionally, so it resumes on its own user SP and
reaches its `sys_exit` (`EL0_SPIN_DONE`, which the judge waits for so "not preempted" and "not finished"
cannot be confused). It is measured from `PRIO_EL0_DISPATCH`, **not** from `aarch64_irq_handler`'s M6e
`EL0_IRQS_AT_EL0`: the virt boot also ticks at EL2 before the JC3 drop, where SPSR_EL1 is RESET-UNKNOWN,
so a zero there would be counted as an EL0 preempt that never happened. `virt_el0_start_maybe` stages
exactly two EL0 tasks, `el0-hello` (one non-blocking `sys_write`, then `sys_exit`) and `el0-spin` (no
syscall at all before its exit); neither can yield, so a cooperative boot dispatches each exactly once
and the counter reads exactly 2. A third dispatch is EL0 preemption.

## ORIN-APSRUN — every secondary joins at EL1 (**default ON for tegra**; `UNAOS_NOAPSRUN` opts out)

**Peter, 2026-09-08, verbatim: "WE ARE STILL ONLY ON ONE CORE."** This section records what the
render11 wire actually said, because the obvious reading of it was wrong and the correction is the
whole arc.

### The diagnosis the wire refutes

The render11 capture (`boot-render11-B-full.log`) ends its SMP block with

```
:: AARCH64 SMP: ORIN-SMP-3 5/5 secondaries online via PSCI CPU_ON (DTB /cpus oracle); AP timer PPI stretch deferred (JC3) ::
```

and that line invites exactly one conclusion: the five secondaries were woken by `CPU_ON` and then
parked tickless, so they never entered the scheduler. **That conclusion is false, and the same
capture falsifies it.** Between the `CPU_ON` successes and the line above, the log carries

```
:: AARCH64 SMP: AP 1 online (aff=0x00000100) ::
:: AARCH64 SMP: c1 timer PPI live (tick 1) ::
```

five times over, once per AP. `c<N> timer PPI live` is `timer::on_tick`'s own first-tick witness,
emitted from the AP's own timer IRQ — it cannot be printed by a core whose PPI never fired. JC3
promoted the deferred stretch long ago: `smp_virt::__secondary_rust_virt` calls
`timer::arm_this_core_ap()` (which registers the core in `AP_LOCAL_TICK`, so it advances its own
`percpu.ticks` and never the shared `TICKS`/`ms()` clock — the double-count the deferral was ever
about) and then `sched::secondary_run(core)`, which `mark_online`s it and enters `run()`. The
`[bsprun] host` line agrees: `online=0x3f`.

**The line was stale prose.** It is printed by the BSP inside `start_secondaries`, before any
AP has reached its arm, so the BSP was asserting a state it had not measured — and a line that
asserts an unmeasured state is worse than no line, because it is believed. It cost this arc's first
diagnosis. It now reports only what the BSP knows (how many checked in) and names the witnesses that
answer the rest.

### The actual park site

`smp_virt.rs:344` (pre-arc), the `#[cfg(feature = "orinel1ap")]` block in `__secondary_rust_virt`:
compiled out. Every AP therefore ran the path immediately around it — bring-up, tick, `run()` — at
**EL2**, replaying the BSP's EL2 regime, and never called `sched::mark_el1_core()`.

The consequence is one field on the `[bsprun] host` line: `el1cores=0x1`.

`sched.rs`'s EL0-EL1CORE filter admits an EL0 task only onto a core that has MEASURED itself at EL1
(`EL1_CORE_MASK`, `sched.rs:3218`), because an `eret` at EL2 with `HCR_EL2.E2H==0` banks `ELR_EL2` —
the convicted board-killer. The filter was always right. What was missing is that only the boot core
was ever made ELIGIBLE, so `el0_placement_possible(CPU_AUTO)` (`sched.rs:3372`) had exactly one
candidate and the shell, the render pump, the pointer poll and every `bg` shared core 0 while five
ticking cores steal nothing but kernel tasks. **That is "only one core" as the operator experiences
it, and it is why the pointer goes sluggish when programs run.**

sched.rs had already named this as its own disposal condition, in the EL0-EL1CORE block: *"WHEN TO
DELETE THIS: when the `smp_virt` secondaries drop to EL1 before entering `secondary_run`."*

### What changed

The AP drop mechanism is **ORIN-EL1AP's, unchanged statement for statement** — the seat claim, the
bounded wait for the BSP-published EL1 root, the `ICC_SRE_EL2.Enable` grant, the latch save/restore,
and the verbatim reuse of `enable_el1_regime` + `drop_el2_to_el1_tegra` on the AP (every register
that sequence writes is per-core banked, so running it on an AP programs that AP's copy and nothing
else). `apsrun` widens seven of its `#[cfg]`s to `any(orinel1ap, apsrun)` and changes **one
constant**: `boot_tegra::EL1AP_SEATS`, from `1` to unbounded. Three things are genuinely new:

* **`boot_tegra::publish_el1_root`** — publish `mmu_tegra`'s EL1-precise twin (`mmu.ttbr0_el1`)
  BEFORE the first `CPU_ON`, folded onto the line that carries `start_secondaries`'s attribute
  in `main.rs` (code-before-attribute; zero source lines added, so no `panic::Location` in that file
  moves and the knob-off `kernel8.img` keeps its hash). ORIN-EL1AP's single claimant waited for
  `drop_to_el1` to publish, which is past the entire PCIe/xHCI/SD probe stretch. With one AP that is
  a curiosity; with five it is **the boot-12 shape** — five Orin cores spinning against shared state
  starved the boot core's cooperative xHCI HID poll into "keyboard+mouse armed but ZERO deliveries"
  (`timer.rs`, `this_core_has_local_tick`). Deleting the wait is the fix; tuning it is not. It is the
  same value from the same expression `drop_to_el1` is handed below, so nothing can drift, and
  `drop_to_el1` still stores it (idempotent).
* **`boot_tegra::capture_bsp_latch_once`** — the one place where five seats is not the same code as
  one. "Load `JM6_EL2_LATCH`, drop, store it back" is exact for a single claimant. With five racing
  claimants, AP2 can snapshot in the window after AP1's `eret` has overwritten the latch and before
  AP1's restore, and would then faithfully "restore" AP1's DROP values as the BSP's — making
  `timer.rs`'s `[irqel2a]` witness print an AP's `HCR_EL2` while calling it the BSP's. The BSP's four
  values are now captured exactly once, before any drop, behind a three-state gate; every restore
  writes the same four values and is idempotent.
* **The `[apsrun]` witnesses** (below).

**No protection is relaxed.** Each AP installs `L1_EL1` — RAM at `AP[2:1]=0b00` (EL1 RW, no EL0
access, EL1-executable), Device `UXN|PXN|nGnRE` — and the same absolute `SCTLR_EL1` `M|C|I|RES1`
literal the BSP uses. WXN, the page permissions and the EL0 window's own tables are untouched.

### What the wire should say on the next boot

Per AP, in this order (the `[el1ap]` lines are ORIN-EL1AP's, now printed five times):

```
:: tegra: [apsrun] EL1 root published EARLY (TTBR0_EL1=0x…) — APs drop without waiting on the BSP ::
:: tegra: [el1ap] seat claimed by cpu=1 — waiting up to 30 s for the BSP EL1 root ::
:: tegra: [el1ap] cpu=1 dropping EL2 -> EL1 (TTBR0_EL1=0x…, the BSP-installed L1_EL1) ::
:: SCHED: [el0core] el1 core MEASURED: cpu=1 mask=0x3 (EL0-EL1CORE) ::
:: AARCH64 SMP: [el1ap] cpu=1 LANDED at EL1 — stamped=true el1cores=0x3 irq=unmasked (EL0-EL1CORE) ::
:: [apsrun] cpu 1 tick armed — periodic CNTP at EL1 (250 Hz, PPI30), own redistributor, local-only clock ::
:: [apsrun] cpu 1 joins run() at EL1 — el1cores=0x3 (EL0 placement candidate; ORIN-APSRUN) ::
```

with the mask growing `0x3, 0x7, 0xf, 0x1f, 0x3f` across cores 1..5 (in whatever order they race),
and then, at the terminus:

```
:: [bsprun] host core=0 el=1 -> HOSTING (online=0x3f el1cores=0x3f hosts=0x3f; …) ::
[el0live] … | where hosts=0x3f el0cpus=0x… lastcpu=N | …
```

`hosts` and the `[el0live]` `where` group are new and exist because **`HOSTING` was true on
render11**: the bool says only that SOME core can host, so a machine with one candidate printed the
same word as a healthy one. `hosts` is that predicate's witness SET (`online & el1cores`, per core),
`el0cpus` the set of cores an EL0 thread has actually run on, and `lastcpu` the core that ran one
most recently (`-1` = never). `hosts=0x1` is the defect itself, on a line the operator already reads
every window.

### FAIL shapes, stated in advance

* **A hang after `[apsrun] cpu N tick armed` with no `joins run()` from that core** — the PPI fired
  into a core that was not ready for it. The ordering that prevents it is three statements earlier:
  `percpu::init` (TPIDR_EL1) → `exceptions::install` (VBAR_EL1) → `enable_irq`, all strictly before
  the arm. A hang there indicts one of those three, not the timer.
* **An exception on an AP** names the missing per-core state directly: a data abort resolving
  `this_cpu()` is TPIDR_EL1 (the `percpu::init` re-seed), a fetch abort or a silent death right after
  the `eret` is VBAR_EL1 (`exceptions::install`), and an UNDEF on `msr CNTP_CTL_EL0` is
  `CNTHCTL_EL2.EL1PCEN` (which the drop asm sets — so it would indict the drop, not the arm).
* **`[el1ap] REFUSED cpu=N — post-eret CurrentEL=…`** — fail-closed per core: that core stays an EL2
  scheduler participant exactly as today and `el1cores` keeps the bits it has. A partial success is a
  legal outcome; `el1cores=0x7` hosts EL0 on three cores.
* **No `[apsrun]` line at all** — the feature is not in the image. `strings -a kernel.elf | grep -c
  '\[apsrun\]'` before blaming the board.

### Preemption on an AP — the audit whose premise this arc changes

`gic.rs`'s post-EOI `timer_preempt` arm carries an IRQEL-CORE audit that ends *"on this board nothing
is placeable there (EL1 filter) and AP queues are empty by construction."* **Both clauses stop being
true here** — that is the point of the arc — so the audit's remaining half is what carries: an AP's
preemption rides the EL-neutral `switch_context` through `__vec_irq`, whose `irq_bank!`/`irq_unbank!`
are RUNTIME `CurrentEL` branches on `tegra` (`exceptions.rs`), so an IRQ taken at EL1 on an AP banks
`ELR_EL1`/`SPSR_EL1` correctly — the identical mechanism ORIN-BSPRUN flew on core 0 at render8. This
is the arc's principal metal risk and it is named here rather than discovered at the bench.

### Gate reach

⚠ **QEMU models no Tegra234.** Every site is `tegra`-gated: `boot_tegra.rs` is
`#[cfg(all(target_arch = "aarch64", feature = "tegra"))]` (`arch/aarch64/mod.rs:29`),
`start_secondaries` is `#[cfg(feature = "tegrasmp")]`, and `apsrun` implies `tegrasmp` implies
`tegra`. The `arm`/`test-arm` QEMU-`virt` legs compile **none** of it, so **no `foreman` spec row can
red-without / green-with this change** — a row keyed on `[apsrun]` would be a check that cannot fire.
Both polarities are TYPE-CHECKED (`arm-tegra-apsrun` arms it alongside `orinel1ap`, which is the one
closure where `EL1AP_SEATS` has two candidate definitions and the `not(apsrun)` arm must be proven to
lose; `arm-tegra` / `arm-tegra-el0` / `arm-tegra-el1ap` keep the disarmed polarity, which is not a
vacuous twin — knob-off there is no drop block, no witnesses, and neither new `boot_tegra` fn). The
behaviour is PROVEN only by an attended bench flight.
