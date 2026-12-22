# SD Host Controller (SDHCI) — x86

The 2012 rMBP has a built-in SD card reader. Until SDHC-1 the x86 kernel could not
see it, and the reason was structural rather than accidental: `PciScanner::scan()`
matched exactly one PCI class triple and returned on the first hit, so the only
block device this architecture could reach was a USB mass-storage LUN behind that
one controller.

Sections 1–5 record **SDHC-1 milestone 1**: the enumeration widening and the
read-only discovery witness. Milestone 1 deliberately stops at discovery — it
programs nothing and transfers nothing.

Section 6 records **SDHC-2 milestone 2**: claiming and driving the controller
through card identification to a verified single-block read. Milestone 1's lines
are still emitted first and unchanged, so the two logs stay comparable.

---

## 1. What the enumeration used to be

`drivers/pci.rs`, `PciScanner::enumerate_buses()`:

```rust
if class_code == 0x0C && subclass == 0x03 && prog_if == 0x30 {
    return Some((Self::get_bar_address(bus, device, func), bus, device, func));
}
```

Class 0x0C / subclass 0x03 / progIF 0x30 is xHCI, and the `return` ends the walk.
Storage-class functions — mass storage (class 0x01) and SD host controllers
(class 0x08 / subclass 0x05) — were never examined, never reported, and never
reachable.

## 2. The widening (SDHC-1)

`PciScanner::storage_inventory()` is a **separate pass** over the same bus/slot/
function space. `enumerate_buses()` is untouched, so xHCI discovery is
byte-identical in behavior; the storage census is additive.

It reports one line per storage-class function:

| Match | Inventory tag | Status |
| --- | --- | --- |
| class 0x08 / subclass 0x05 | `sdhci` | SD Host Controller — the SDHC-1 target |
| class 0x01 / subclass 0x00…0x08 | `scsi` `ide` `raid` `ata` `sata` `sas` `nvm` | inventoried for the record; no driver on this arch |
| class 0x01 / other subclass | `mass-storage` | inventoried for the record |

`storage_inventory()` returns the class-0x08/0x05 functions in discovery order for
the SDHC probe. It issues **no config-space write**: BAR0 is read as the firmware
left it and is never *sized* (sizing needs the write-all-ones / restore dance on
the BAR register), and no COMMAND bit is touched.

Census line format:

```text
[PCI-STOR] storage-class census (class 0x01 mass-storage, class 0x08/0x05 SDHCI)...
[PCI-STOR] bdf B:S.F VVVV:DDDD class=CC sub=SS progif=PP (kind) bar0=0xADDR
[PCI-STOR] no SD host controller (class 0x08/0x05) on this machine    # when none matched
```

## 3. The milestone-1 witness (`drivers/sdhc.rs`)

`drivers::sdhc::probe()` is called from `arch::x86_64::pci::init()` **after** the
GPU dispatch (paging and the frame allocator that the MMIO mapping needs are long
up) and **before** the network-controller block — that block `return`s early on a
non-Intel NIC, which on the 2012 rMBP (Broadcom Wi-Fi) would otherwise swallow the
witness entirely.

For each SD host controller it maps BAR0 Uncacheable via
`arch::memory::map_mmio_window(bar0, 0x1000)` — the same seam the GPU drivers use
for their BARs — and reads four registers:

| Offset | Register | What it answers |
| --- | --- | --- |
| `0xFE` | Host Controller Version (16-bit) | which SDHCI specification version, plus the vendor version |
| `0x40` | Capabilities | base clock, max block length, voltage support, DMA/high-speed/64-bit, slot type |
| `0x44` | Capabilities_2 | UHS-I modes, driver strength, clock multiplier (raw) |
| `0x24` | Present State | is a card in the slot right now, is card-detect stable, write-protect pin |

Specification Version Number (bits 7:0 of `0xFE`) decodes as `0x00`→1.00,
`0x01`→2.00, `0x02`→3.00, `0x03`→4.00, `0x04`→4.10, `0x05`→4.20; anything else is
reported as `unknown` rather than guessed.

### Read-only, and why that matters

The module issues **no MMIO write of any kind**: no software reset, no clock or bus
power programming, no voltage switch, no command, no DMA, no interrupt enable. It
also does not enable the function's memory decode. If the firmware left decode off
or BAR0 unassigned, the honest result is to say so and stop — which the probe does,
with a named reason. A controller the firmware left quiescent is therefore observed
exactly as quiescent, so the next sitting's serial log is evidence about *the
machine*, not about anything the kernel did to it.

### Witness format

One block per SDHCI function, all lines prefixed `[sdhc]`:

```text
[sdhc] bdf B:S.F VVVV:DDDD bar0=0xADDR cmd=0xCCCC mem-decode=1
[sdhc] bdf B:S.F hcver=0xVVVV spec=3.00 vendor-ver=0x00
[sdhc] bdf B:S.F caps=0x........ caps2=0x........ base-clk=NNMHz max-blk=512 v3.3=1 v3.0=0 v1.8=1 sdma=1 adma2=1 hispeed=1 64bit=0 slot=removable
[sdhc] bdf B:S.F present=0x........ card-inserted=1 cd-stable=1 write-protected=0
```

The probe stops after the first line, with exactly one of these, when it cannot
proceed:

```text
[sdhc] no SD host controller found (class 0x08/0x05)
[sdhc] bdf B:S.F bar0 unassigned by firmware — no MMIO probe
[sdhc] bdf B:S.F bar0 is an I/O BAR (io=0xADDR) — MMIO probe skipped
[sdhc] bdf B:S.F memory decode OFF (cmd=0xCCCC) — MMIO probe skipped (read-only: we do not enable it)
```

## 4. QEMU coverage

QEMU's generic `sdhci-pci` reports the *same* class triple as the rMBP's reader
(class 0x08 / subclass 0x05), so the probe has real coverage in the x86 headless
gate. `builder/src/main.rs` attaches it **default-on**, last in the device list so
no existing device's PCI slot assignment moves:

```
-device sdhci-pci,id=sdhci0
-drive if=none,id=sdcard0,format=raw,file=target/sdcard.img
-device sd-card,bus=sd-bus,drive=sdcard0
```

Notes:

- QEMU names `sdhci-pci`'s child bus plainly `sd-bus` (`hw/sd/sdhci.c`), **not**
  `<id>.sd-bus`. Getting this wrong makes QEMU refuse to start at all, which
  presents as an empty serial log rather than a failing test.
- `target/sdcard.img` is a blank 16 MiB file, created on demand. Power-of-two size
  is a QEMU `sd-card` requirement. Milestone 1 transfers no data; the card exists
  so the present-state witness is not trivially empty.
- **`UNAOS_NOSDHCI=1`** opts out (no controller, no card). This is a QEMU *argument*
  knob only — no kernel feature — so the media is byte-identical whichever way it
  points. Mapped in both `unaos/arroyo` and `builder/src/main.rs`.

### Observed on the gate (QEMU 10.2, `pc-q35-10.0`)

```text
[PCI-STOR] storage-class census (class 0x01 mass-storage, class 0x08/0x05 SDHCI)...
[PCI-STOR] bdf 0:5.0 1b36:0007 class=08 sub=05 progif=01 (sdhci) bar0=0x81085000
[PCI-STOR] bdf 0:31.2 8086:2922 class=01 sub=06 progif=01 (sata) bar0=0x0
[sdhc] bdf 0:5.0 1b36:0007 bar0=0x81085000 cmd=0x0007 mem-decode=1
[sdhc] bdf 0:5.0 hcver=0x2401 spec=2.00 vendor-ver=0x24
[sdhc] bdf 0:5.0 caps=0x057834b4 caps2=0x00000000 base-clk=52MHz max-blk=512 v3.3=1 v3.0=0 v1.8=1 sdma=1 adma2=1 hispeed=1 64bit=0 slot=removable
[sdhc] bdf 0:5.0 present=0x01ff0000 card-inserted=1 cd-stable=1 write-protected=0
```

The class-0x01 line is the widening proving itself on a device nobody was looking
for: the q35 machine's ICH9 SATA controller, previously invisible to this kernel.

Negative control (`UNAOS_NOSDHCI=1`):

```text
[PCI-STOR] bdf 0:31.2 8086:2922 class=01 sub=06 progif=01 (sata) bar0=0x0
[PCI-STOR] no SD host controller (class 0x08/0x05) on this machine
[sdhc] no SD host controller found (class 0x08/0x05)
```

## 5. What milestone 1 does not answer — and how it was answered

QEMU-green is not hardware. The open question this witness exists to settle on the
bench is whether the 2012 rMBP exposes its reader as a PCIe SDHCI function at all
(as opposed to behind an internal USB bridge, which is how some Apple readers of
that era are wired), and if so at which spec version and base clock. That decides
what a milestone-2 bring-up sequence has to look like. Read the answer off the
`[PCI-STOR]` / `[sdhc]` lines of the next attended rMBP boot; if `[PCI-STOR]`
reports no class-0x08/0x05 function, the reader is not on PCI and the SDHCI arc
should stop there.

### The go/no-go, and the exact standing of the evidence

The GR9 brief records that a GR8 bench census found the reader as a **PCIe SDHCI
3.00 controller at `14e4:16bc`**, with ADMA2 and 64-bit addressing. `14e4:16bc`
is a Broadcom BCM57765-family SDXC/MMC card reader, which is consistent with the
part in this machine. That is a **go** for milestone 2.

It is recorded here with its provenance, because the standing of that evidence
matters: **no serial log carrying those lines is committed to this repository**,
and the string `16bc` appears nowhere in the tree. The go therefore rests on a
bench observation reported through the brief, not on an artifact this document
can point at. Two consequences, both honoured by the milestone-2 driver:

1. **Nothing is hard-coded from it.** The driver matches on class 0x08/0x05, never
   on `14e4:16bc`; it reads the spec version and drives the divider encoding that
   version implies; it takes the base clock, the supported bus voltages, and the
   addressing mode from the hardware on every boot. If the reported capabilities
   are wrong, the driver still does the right thing — or stops with a named reason.
2. **The next attended boot re-establishes the evidence.** The `[sdhc] raw …` line
   prints the version and capability words verbatim before anything is decoded from
   them, so the bench log becomes the artifact this section currently lacks.

---

## 6. Milestone 2 (SDHC-2) — driving the controller

Milestone 2 turns the read-only observer into a driver. It claims the function,
resets the controller, programs bus power and the SD clock, runs the card
identification ladder, and reads one block — verified. Milestone 1's discovery
lines are all still emitted first and unchanged, so a milestone-2 log is directly
comparable with a milestone-1 log up to the `claim` line.

The strategic point: this path reaches a card **without xHCI and without USB
Bulk-Only Transport**. None of the ring, phase-desync, or rescue-ladder machinery
of the previous two rounds sits underneath it.

### 6.1 Scope held on purpose

| Held | Why |
| --- | --- |
| **PIO only; Bus Master left as firmware set it** | No DMA is issued, so the controller never needs to master the bus. Enabling it would grant a capability nothing here uses. |
| **1-bit bus, default speed (≤25 MHz)** | A 4-bit bus needs ACMD6 and a Host Control 1 change; high speed needs CMD6. Neither is required to read a block. |
| **No `drivers::block` registration** | The x86 block layer has **no backend selector** — `publish_usb_geometry` claims the global `BLOCK_DEVICE` unconditionally — so a card registered there would silently fight the USB stick for that slot. This is the PI-FS-2 clobber the aarch64 side already documents, in reverse. Geometry is published through `sdhc::card_num_blocks` / `sdhc::read_block_512` instead. Wiring it in needs an arc that gives x86 a real selector. |
| **No ADMA2, no multi-block** | See §6.6. |

Registers are named and accessed at their **spec-defined widths** (8/16/32), not
through the Broadcom 32-bit combined views `drivers::emmc2` uses. Those work on the
Pi because the VideoCore wrapper serves them; a generic SDHCI part is only required
to honour the widths the spec assigns.

### 6.2 The two fields that are traps

The witness rule exists because this project has convicted six instrument lies, each
a field read at a moment the hardware defines it as meaningless. This controller
offers two more, and the driver's ordering is built around them:

- **Card Inserted** (Present State bit 16) is **undefined while Card State Stable**
  (bit 17) reads 0 — and *Software Reset For All restarts the debounce*, so the
  reading taken immediately after the reset is exactly the meaningless one.
  `wait_card_detect` waits for the stable bit first, and reports a debounce that
  never settles as **its own outcome** rather than collapsing it into "no card".
- **Internal Clock Stable** (Clock Control bit 1) reads 0 on a healthy controller
  whose internal clock has not been enabled — bit-for-bit what a dead one reads. It
  is only polled after Internal Clock Enable has been written.

A third, less obvious: **Interrupt Status Enable must be armed before any polling.**
With it at 0, every Interrupt Status poll reads a permanent 0, which makes a working
controller indistinguishable from a dead one. Signal Enable stays 0 — this driver is
polled, not interrupt-driven.

The response registers are likewise only valid after Command Complete; before that
they hold the *previous* command's response, which is the most convincing kind of
wrong answer.

### 6.3 Clock programming carries both encodings

The divider encoding depends on the controller's spec version, and picking wrong
selects a wildly incorrect frequency that presents as "the card never answers":

- **spec 3.00+** — 10-bit divided clock, `SDCLK = base / (2·N)`, N split across
  ClockControl[15:8] and [7:6].
- **spec ≤ 2.00** — the field is **one-hot**: `0x00` = base, `0x01` = base/2,
  `0x02` = base/4, `0x04` = /8, … `0x80` = /256.

QEMU's `sdhci-pci` reports spec 2.00 while the rMBP's reader is expected at 3.00, so
both legs are live paths, not defensive padding.

### 6.4 Addressing is cross-checked, never guessed

A block-addressed card takes an LBA where a byte-addressed card takes a byte offset.
Believing the wrong one does not fail — it reads the wrong 512 bytes, silently,
forever. **CCS (ACMD41 bit 30) is the authority.** It is then cross-checked against
the CSD structure version, which the card derives from the same fact (high capacity
⇒ CCS=1 and CSD v2; standard ⇒ CCS=0 and v1). If they disagree the driver stops
rather than picking one. Two independent registers agreeing is what makes either of
them evidence.

Both addressing modes bound their argument against the 32-bit Argument register
rather than truncating into it: a silently wrapped address reads a real block, just
the wrong one.

### 6.5 Proving the block came from the card

Reading 512 bytes is easy; reading 512 bytes that are demonstrably the addressed
block of the addressed card is the deliverable. Three independent claims:

1. **LBA 0 read twice fingerprints identically** — falsifies FIFO residue and a
   desynchronised drain. Says nothing about *which* block the bytes came from.
2. **LBA 1 fingerprints differently** — falsifies the failure claim 1 is blind to:
   an address argument that never reaches the card, so every read serves the same
   staged buffer. Reported as an observation, not asserted as a pass (a card whose
   first two sectors genuinely match would read the same).
3. **The MBR cross-check** — if LBA 0 carries the `55 AA` boot signature, its
   partition table is an *independently-authored description of the same card*,
   written by whatever formatted it. Every partition extent must fit inside the
   capacity derived from the CSD. An extent past that capacity convicts the CSD
   parse or the addressing mode — the two things otherwise unfalsifiable from
   inside one boot.

A card with no MBR signature cannot supply claim 3; the log says the check is
**UNAVAILABLE on that card** rather than quietly omitting it.

Verification runs through the *public* `read_block_512` after the card is published,
so what it exercises is what a later caller would get.

### 6.6 Where milestone 2 stops, and why

**It stops after the verified single-block read. ADMA2 and multi-block are not
attempted.**

The reason is not effort. Steps 1–4 cannot be established sound without metal: QEMU
was not run this round (by direction), and QEMU would not be a verdict for this path
in any case. Building a DMA engine on top of an unverified PIO path would put two
unproven layers into one log, and a failure would not say which layer it indicted.
ADMA2 is milestone 3, gated on this boot's witness.

### 6.7 The witness a metal boot prints, in order

Healthy path, one controller, card present, MBR-partitioned:

```text
[PCI-STOR] storage-class census (class 0x01 mass-storage, class 0x08/0x05 SDHCI)...
[PCI-STOR] bdf B:S.F 14e4:16bc class=08 sub=05 progif=01 (sdhci) bar0=0xADDR
[sdhc] bdf B:S.F 14e4:16bc bar0=0xADDR cmd=0xCCCC mem-decode=1
[sdhc] claim bdf B:S.F mem-decode already ON (cmd=0xCCCC) bus-master=0 (PIO only)
[sdhc] map bdf B:S.F bar0=0xADDR len=0x1000 uncacheable
[sdhc] raw bdf B:S.F hcver=0xVVVV caps=0x........ caps2=0x........ present=0x........ hostctl1=0xHH pwrctl=0xPP clkctl=0xCCCC
[sdhc] bdf B:S.F hcver=0xVVVV spec=3.00 vendor-ver=0xVV
[sdhc] bdf B:S.F caps=0x........ caps2=0x........ base-clk=NNMHz max-blk=512 v3.3=1 v3.0=0 v1.8=1 sdma=1 adma2=1 hispeed=1 64bit=1 slot=removable
[sdhc] bdf B:S.F present=0x........ card-inserted=1 cd-stable=1 write-protected=0
[sdhc] reset-all srst=0x00 cleared=1 (bound 100ms)
[sdhc] power sel=0x0e pwrctl=0x0f v=3300mV on=1 (healthy-idle pre-power reading is 0x00)
[sdhc] clock mode=10bit base=NNNNNNNNHz target=400000Hz actual=NNNNNNHz clkctl=0xCCCC stable=1 sd-clk-en=1
[sdhc] card-detect present=0x........ cd-stable=1 card-inserted=1 cd-pin=1 wp-switch=1 (bound 100ms)
[sdhc] bdf B:S.F bus ready: powered, 400000Hz identification clock, card present
[sdhc] cmd0 go-idle ok
[sdhc] cmd8 send-if-cond resp0=0x000001aa echo=0x1aa ok (v2.00+ card)
[sdhc] acmd41 ocr=0x........ powered-up=1 ccs=1 (block-addressed) after N polls
[sdhc] cmd2 cid raw=[0x........,0x........,0x........,0x........]
[sdhc] cid mid=0xMM oid=OO pnm=PPPPP prv=N.N psn=0x........ mdt=YYYY-MM
[sdhc] cmd3 resp0=0x........ rca=0xRRRR
[sdhc] cmd9 csd raw=[0x........,0x........,0x........,0x........]
[sdhc] csd v2 c_size=NNNNN -> blocks=(c_size+1)*1024
[sdhc] card NNNNNNNN blocks x512 = NNNNNMiB class=SDHC addressing=block (ccs governs, csd v2 agrees)
[sdhc] cmd7 select ok (transfer state)
[sdhc] cmd16 set-blocklen=512 ok
[sdhc] clock mode=10bit base=NNNNNNNNHz target=25000000Hz actual=NNNNNNNNHz clkctl=0xCCCC stable=1 sd-clk-en=1
[sdhc] transfer clock NNNNNNNNHz engaged
[sdhc] bdf B:S.F CARD IDENTIFIED — NNNNNNNN blocks, block-addressed, csd v2
[sdhc] read lba0 ok (512 bytes)
[sdhc] lba0 head=.. .. .. .. sig=[0x55,0xaa] fnv=0x................
[sdhc] verify repeat lba0 fnv=0x................ match=1 (...)
[sdhc] verify lba1 fnv=0x................ differs-from-lba0=1 (...)
[sdhc] verify mbr p0 type=0xTT start=NNNN count=NNNNNNNN end=NNNNNNNN fits-capacity=1
[sdhc] verify mbr bdf B:S.F: partition extents vs CSD capacity NNNNNNNN blocks -> all-fit=1 (...)
```

**How to read the result without the author present.** The milestone succeeded iff
the log reaches `verify mbr … all-fit=1` with `match=1` and
`differs-from-lba0=1`. Anything short of that stops at a line that **names its own
reason**; the ladder never continues past a failure. The lines worth checking first
if it stops early:

| Last line seen | What it means |
| --- | --- |
| `bar0 unassigned` / `bar0 is an I/O BAR` / `memory decode did not stick` | The function is not claimable; nothing was programmed. |
| `reset-all … cleared=0` | The controller does not answer its own reset — check the raw `caps`/`hcver` line above it for a bus that reads back all-ones. |
| `power: caps … advertise NO supported bus voltage` | The capability word is implausible; compare it against the `raw` line. |
| `clock: Capabilities base-clock field is 0` | The controller does not report its clock and x86 has no second source (no VideoCore mailbox). Milestone 3 would need an alternative source. |
| `card-detect: debounce never settled` | Card presence is genuinely **undefined**, not absent. |
| `bus is up … but NO CARD is inserted` | The bring-up worked; put a card in. |
| `cmd8 … FAILED` | Pre-v2.00 card, or the bus is not carrying the card's answer. This milestone identifies v2.00+ cards only. |
| `MISMATCH: acmd41 ccs=… but csd structure=…` | The two addressing witnesses disagree; do **not** trust any read taken past this point in a future build that ignores it. |
| `all-fit=0` | The CSD parse or the addressing mode is wrong. This is the loudest failure the milestone can produce and it is a real defect, not a bad card. |

### 6.8 Knobs

**None added.** Milestone 2 is default-on with no new environment knob and no new
cargo feature, so there is no way for it to ship disabled with a green gate. Every
hardware wait is bounded in rdtsc units against the TSC the ACPI PM timer calibrated
long before `pci::init`, so a dead or absent controller costs bounded milliseconds
and one named line rather than freezing a serial-less laptop.

`UNAOS_NOSDHCI=1` (§4) is unchanged and remains a QEMU-argument knob only.

## 7. Milestone 3 (SDHC-3) — ADMA2 + multi-block

Milestone 2 stopped at a verified single-block PIO read and said why (§6.6): a DMA
engine stacked on an unverified PIO path puts two unproven layers into one log, and a
failure does not say which layer it indicts. Milestone 3 takes that argument
seriously and applies it to itself. It lands in three rungs, each of which is a
complete, shippable driver:

| Rung | What is new | What is still trusted from below |
| --- | --- | --- |
| **3a** | CMD18 command semantics (multi-block + Auto CMD12) | the FIFO drain, the command layer, PIO |
| **3b** | Bus Master, a descriptor table, ADMA2 | the CMD18 semantics 3a proved |
| **3c** | the A/B verdict and the fallback policy | both of the above |

So if 3b's engine misbehaves on metal, 3a's `match=1` line — printed in the *same
boot*, above it — has already excluded "multi-block is wrong" as the explanation.

### 7.1 Multi-block PIO (the control extended)

`read_blocks_512_pio` issues one CMD18 READ_MULTIPLE_BLOCK for up to
`MB_MAX_BLOCKS` = 64 blocks (32 KiB), with Block Count Enable, Auto CMD12, and the
same block-by-block FIFO drain milestone 2 verified. **No DMA, no Bus Master, no new
grant to the device** — the risk surface added by this rung is exactly the command
encoding and nothing else.

Three things about it are not cosmetic:

* **Block Count Enable is required, not optional.** Auto CMD12 makes the controller
  issue the closing STOP_TRANSMISSION itself; the block counter is what tells it when
  the transfer ended. Enabling the one without the other leaves the card streaming.
* **Auto CMD12 has its own error bit.** Error-half bit 8 (`INT_ERR_AUTO_CMD`, bit 24
  of the combined status word) was already inside `INT_ERR_ANY`'s `0xFFFF_0000` mask,
  so it already convicted; milestone 3 adds it to `int_error_name` so the failure line
  says `auto-cmd12` instead of `other-error`.
* **Every failure path closes the CARD, not just the host.** `abort_data_transfer`
  issues CMD12 and *then* resets the CMD/DAT circuits. The controller-side reset clears
  only the host's circuits; an aborted CMD18 leaves the card in data state, and the
  next command issued to it is rejected for a reason that has nothing to do with that
  command. One failure would become a cascade indicting the wrong step — the exact
  class of misdiagnosis this driver exists to prevent.

The witness, `verify_multiblock`, runs from `bring_up` right after §6.5's
verification. It reads LBA 0–7 as **eight separate CMD17s through the unmodified
public `read_block_512`**, then reads the same eight blocks as **one CMD18**, then
compares them byte for byte:

```text
[sdhc-mb] window lba=0 blocks=8 match=1 first-diff=none ctl-fnv=0x................ mb-fnv=0x................
```

`read_block_512` is byte-for-byte the function milestone 2 verified on metal, and
milestone 3 does not touch it in any rung. That is what makes this a control rather
than two runs of the same code agreeing with each other.

Reading the result:

| Log | Meaning |
| --- | --- |
| `window … match=1 first-diff=none` | CMD18 delivered the same bytes as eight CMD17s. |
| `window … match=0 first-diff=blkN,offM` | They ran and disagreed. The offset is the evidence: `off0` of some block means a lost block boundary, `off ≡ 0 (mod 4)` a lost word. |
| `cmd18 … FAILED int=0x........ (name)` and **no `match=` line at all** | CMD18 never completed. The named reason is on that line; the absence of a verdict line is itself the signal. |
| `control cmd17 lba=N FAILED` | The control is unavailable, so there is no comparison — reported as such, never as a multi-block verdict. |
| `SKIPPED — card holds N blocks` | The card is smaller than the 8-block window. |

The destination buffer is pre-filled with a `0xA5` sentinel before the transfer, so
"the transfer wrote nothing" cannot masquerade as "the transfer matched" — which a
zeroed buffer compared against a zeroed control would.

All waits are bounded in the same rdtsc units as milestone 2: `DATA_TIMEOUT_MS`
(200 ms) per block for Buffer Read Ready, `DATA_TIMEOUT_MS` for Transfer Complete,
and `abort_data_transfer`'s CMD12 and reset are bounded by `CMD_TIMEOUT_MS` and
`RESET_TIMEOUT_MS` respectively. No unbounded spin is added anywhere.

### 7.2 The ADMA2 engine and the DMA contract

This is the first DMA in the driver and the first time the SDHCI function is ever
granted Bus Master. The engine is built to a contract that is stated here in full,
because every clause of it is load-bearing.

**Descriptor table.** One 4 KiB page, `alloc_zeroed(4096, 4096)`, allocated once at
engine init and never freed. A 4 KiB-aligned 4 KiB region cannot cross a 64 KiB
boundary, so the table satisfies ADMA2's boundary rule *by construction* rather than
by a check that could be wrong. 512 slots; no transfer here uses more than three.

**Data buffer.** A driver-owned 32 KiB bounce (64 × 512 = one `MB_MAX_BLOCKS` chunk),
allocated once, never freed. **DMA lands only here**, and is then copied to the
caller. That buys two things: every caller-alignment and caller-lifetime constraint
disappears, and a DMA write that straggles in *after* a transfer was declared timed
out lands inside memory this driver owns forever — never in a caller's buffer that
has since been freed or reused.

**Physical addresses.** On x86_64 the kernel heap is identity-mapped physical RAM
handed to devices as physical == bus addresses — `arch::x86_64::memory` states this
and prints a `HEAP: WARNING` on serial if the heap window itself ends above 4 GiB —
so `ptr as u64` *is* the bus address, the same seam `drivers::xhci::ring` uses. Two
refusals run before the engine is ever called `Ready`:

* **reachability** — address + length must be below 4 GiB, because the ADMA2-32
  descriptor address field and `REG_ADMA_ADDR` are 32 bits. Above it, the address is
  unreachable, and is refused **by name** rather than truncated into a valid-looking
  address that points at the wrong RAM;
* **alignment** — 4-byte, because the field's low bits are address bits, not flags, so
  a misaligned buffer is a *wrong* address rather than a slow one. The 4096-byte
  layout guarantees it; it is asserted anyway, since a guarantee that is never checked
  is an assumption.

Either refusal yields `Unavailable("dma window above 4GiB")` (or `…misaligned`),
**named on serial** — never a silent drop to PIO.

**Descriptor format.** 32-bit ADMA2 (spec 3.00 §1.13): 8 bytes = `attr:u16 |
length:u16 | address:u32`, attributes Valid(0), End(1), Int(2), Act[5:4] = 10b
(Tran). The builder splits the span at every 64 KiB physical boundary **and** caps
each descriptor at 32 KiB — the first satisfies the boundary constraint, the second
keeps every length inside the 16-bit field without ever relying on the
version-dependent "length 0 means 65536" encoding. Only the last descriptor carries
End; no descriptor carries Int, because the driver is polled and a descriptor
interrupt would raise a status bit nothing consumes. Before the transfer is issued the
lengths are summed and checked against `count × 512`; a mismatch refuses, prints, and
returns `Err(Io)`. A chain describing fewer bytes than the block count demands is
precisely what raises ADMA Length Mismatch on real silicon, and catching it here names
the bug instead of reading it back off the wire.

**Cache and ordering — zero fence instructions, and why.** The buffers are Write-Back
kernel heap and the platform is I/O-coherent: CPU caches and the PCIe DMA path snoop
each other. That is the same contract `drivers::xhci::dma_coherency` documents and
ships on for every xHCI ring and data buffer in this kernel — on x86_64 its clean and
invalidate functions are empty bodies that compile to nothing. Ordering falls out of
x86-TSO plus the UC BAR mapping: descriptor stores go to WB memory, the MMIO writes
that follow (ADMA System Address, then the Command register that issues the transfer)
go to the UC window, and a UC store may not pass earlier stores — so the descriptors
are globally visible before the write that makes the controller fetch them. This is
byte-for-byte the seam the xHCI doorbell already relies on. In the other direction the
UC read of Interrupt Status is the ordering point: PCIe producer/consumer ordering
requires a read returning from the device to push the DMA writes it posted ahead of
itself, so once that read reports Transfer Complete, every byte the engine wrote is in
memory. The compiler is a separate matter from the hardware: the bounce buffer is
filled and read through **volatile** accesses, because the compiler sees a region the
driver wrote a sentinel into and no subsequent writer, and would otherwise be free to
fold a plain read back to the sentinel.

**Bus Master.** Enabled at engine init, read-modify-write on PCI COMMAND bit 2 through
the same accessors `claim` uses, with a before/after readback printed. It is
deliberately **not** enabled in `claim`: that keeps every log line up to and including
the claim line comparable across all three milestones, and it means the grant is made
only after the controller has advertised ADMA2 *and* every address check has passed —
if any of them refuse, the function keeps exactly the capabilities milestone 2 gave
it. If the bit does not read back set: `Unavailable("bus-master did not latch")`.

**Failure path.** On `INT_ERR_ADMA`, any other error, or a timeout during a DMA
transfer, one line carries the raw Interrupt Status, the raw ADMA Error Status (`0x54`,
with bits [1:0] decoded to ST_STOP / ST_FDS / ST_TFR), the ADMA System Address read
back from `0x58` — it advances as the engine walks the table, so it names the faulting
descriptor — and the Auto CMD Error word (`0x3C`). Then a bounded CMD12
STOP_TRANSMISSION, `reset_cmd_dat`, and W1C. The CMD12 is not optional: an aborted
transfer leaves the *card* in data state, and the next command would be indicted for
it.

**ADMA2 is gated on `CAP_ADMA2`, read fresh every boot.** The `14e4:16bc` "SDHCI 3.00
with ADMA2 + 64-bit" note that motivated this milestone is a bench observation with no
committed log, so nothing is hard-coded from it: the capability register decides, and
the mode is 32-bit ADMA2 unconditionally so the unverified 64-bit half of that claim
is never load-bearing.

**The in-boot smoke transfer** reads 8 blocks at LBA 0 and prints:

```text
[sdhc-adma] engine ready bm=1 table=0xPHYS buf=0xPHYS descs-max=512 mode=adma2-32
[sdhc-adma] read lba=0 blocks=8 ok wrote=1 bytes=4096
```

Three readings are distinguishable, which is why a verdict is printed rather than a
status:

| Log | Meaning |
| --- | --- |
| `engine ready …` then `read … ok wrote=1` | The engine ran and DMA-wrote the buffer. |
| `UNAVAILABLE (reason)` and no `read` line | The engine never ran, and the line says why. |
| `read … ok wrote=0` | The transfer completed but the engine wrote nothing into the sentinel-filled buffer — the failure a bare `Ok` would have concealed. |

**One structural change reaches back into 7.1.** A read of exactly one block issues
CMD17 with Multi/Single Block Select clear, not CMD18 with a block count of one — in
*both* the PIO and the ADMA2 path. Both forms are spec-legal, but the single-block
form is the one every card and controller in the field is exercised on, and keeping
the rule identical in both paths is what makes §7.3's A/B comparison meaningful: an
A/B test whose two arms issue different commands for the same window measures more
than the variable under test.

### 7.3 The A/B witness and the fallback policy

**The witness.** `verify_adma_ab` reads three windows — head (LBA 0), middle
(`num_blocks / 2`), tail (`num_blocks - 8`) — each of 8 blocks, each **twice**: once
as eight separate CMD17s through the untouched `read_block_512`, once through the
ADMA2 engine. Then it compares them byte for byte.

```text
[sdhc-ab] window lba=0 blocks=8 match=1 wrote=1 first-diff=none
[sdhc-ab] window lba=NNNNNNN blocks=8 match=1 wrote=1 first-diff=none
[sdhc-ab] window lba=NNNNNNN blocks=8 match=1 wrote=1 first-diff=none
[sdhc-ab] verdict windows=3 match=3/3 — adma2 agrees with the pio control byte-for-byte
```

Three windows and not one, because "wrong only for some addresses" is a real failure
mode: a descriptor built from a truncated or mis-shifted address reads the right bytes
near the start of the card and the wrong ones further in. One window at LBA 0 cannot
see that.

On a mismatch the line prints the **first differing block index and byte offset**,
absolute LBA, and both bytes — the evidence, not a summary. `off0` of a block means a
lost block boundary; an offset ≡ 0 mod 4 means a lost word; anything else, a byte.

If ADMA2 is unavailable the witness prints
`[sdhc-ab] SKIPPED — adma2 unavailable (reason)` rather than vanishing. A witness that
disappears when the thing it measures is absent is indistinguishable from a witness
that was never called.

**The fallback policy.** `read_blocks_512` is the module's public counted read: it
chunks at `MB_MAX_BLOCKS`, uses ADMA2 while the engine is `Ready`, and PIO otherwise.
When a live ADMA2 transfer fails, **three lines are printed before this function can
return success**:

1. the transfer's own failure line — raw Interrupt Status, ADMA error state, faulting
   descriptor;
2. `[sdhc-adma] engine DISABLED — falling back to PIO (reason) …`, once, as the engine
   is latched `Faulted` for the rest of the boot;
3. the PIO retry's own result line.

A driver that quietly retried on PIO and returned `Ok` would report a healthy card
while its DMA engine was dead. **Success is never reported without the failure that
preceded it on the wire.** The `Faulted` latch is what keeps this from becoming noise:
the engine is disabled for the boot, not re-failed and re-printed on every read.

### 7.4 The witness a metal boot prints, in order

Extending §6.7. Everything through `verify mbr … all-fit=1` is milestone 2's, byte for
byte and in the same order; milestone 3 appends:

```text
[sdhc-mb] window lba=0 blocks=8 match=1 first-diff=none ctl-fnv=0x................ mb-fnv=0x................
[sdhc-adma] host-control1 0xHH -> 0xHH readback=0xHH dma-select=0b10
[sdhc-adma] bus-master grant bdf B:S.F cmd 0xCCCC -> 0xCCCC bus-master 0 -> 1
[sdhc-adma] engine ready bm=1 table=0xPHYS buf=0xPHYS descs-max=512 mode=adma2-32
[sdhc-adma] read lba=0 blocks=8 ok wrote=1 bytes=4096
[sdhc-ab] window lba=0 blocks=8 match=1 wrote=1 first-diff=none
[sdhc-ab] window lba=NNNNNNN blocks=8 match=1 wrote=1 first-diff=none
[sdhc-ab] window lba=NNNNNNN blocks=8 match=1 wrote=1 first-diff=none
[sdhc-ab] verdict windows=3 match=3/3 — adma2 agrees with the pio control byte-for-byte
```

Note the ordering: the `[sdhc-adma]` engine lines are printed *after* milestone 2's
verification and after `[sdhc-mb]`, because engine init runs after identification and
the witnesses run in rung order. The `claim` line still reports `bus-master=0` — the
grant happens later, in `adma2_init`, which is what keeps that line comparable with a
milestone-1 or milestone-2 log.

**How to read the result without the author present.** Milestone 3 succeeded iff the
log reaches `[sdhc-ab] verdict windows=3 match=3/3` **and** `[sdhc-mb] … match=1`
appears above it. Rows extending §6.7's table:

| Last line seen / line present | What it means |
| --- | --- |
| `[sdhc-mb] cmd18 … FAILED int=… (name)` and no `[sdhc-mb] window … match=` | Multi-block command semantics failed. Everything below is moot; ADMA2 was never the suspect. |
| `[sdhc-mb] window … match=0 first-diff=…` | CMD18 and CMD17 disagree on PIO, with no DMA involved at all. A driver bug in the drain or the block count, not a DMA bug. |
| `[sdhc-adma] UNAVAILABLE (controller advertises no ADMA2)` | `CAP_ADMA2` read 0 this boot. PIO serves every read; compare against the `caps=` survey line above. **Not** a failure. |
| `[sdhc-adma] UNAVAILABLE (dma window above 4GiB)` | The heap landed above the 32-bit ceiling. Check for the `HEAP: WARNING … above 4 GiB` line much earlier in the boot — the identity/<4 GiB premise this driver relies on is broken. |
| `[sdhc-adma] UNAVAILABLE (bus-master did not latch)` | PCI COMMAND bit 2 did not stick. Compare the `cmd 0x… -> 0x…` readback on the grant line. |
| `[sdhc-adma] UNAVAILABLE (dma-select did not latch)` | Host Control 1 bits [4:3] did not take 10b; the controller may not implement ADMA2 despite the capability bit. |
| `[sdhc-adma] read … ok wrote=0` | The transfer completed but the engine never wrote the sentinel-filled buffer. The controller reported success for a DMA that did not happen — the loudest thing this milestone can find. |
| `[sdhc-adma] … FAILED int=… adma-err=0xEE (ST_FDS…) adma-addr=0x… desc=N` | The engine faulted. `desc=N` names the descriptor; `ST_FDS` means it could not even fetch it (suspect the table address), `ST_TFR` means the data transfer of that descriptor failed. |
| `[sdhc-adma] engine DISABLED — falling back to PIO (…)` | A live transfer failed and the boot continues on PIO. The reads that follow are correct but not DMA; the failure above it is the real event. |
| `[sdhc-ab] SKIPPED — adma2 unavailable (reason)` | No A/B verdict this boot, and the reason is named. |
| `[sdhc-ab] verdict … match=0/3` or `match=1/3` | ADMA2 and PIO disagree about the card's contents. The per-window `first-diff` offsets above are the evidence. This is a real defect, not a bad card. |
| `[sdhc-ab] verdict … NO window could be compared` | Both arms failed or the control failed; this boot carries no verdict either way. |

### 7.5 Knobs — none added

**None**, mirroring §6.8. Milestone 3 is default-on with no new environment knob and
no new cargo feature, so there is no way for it to ship disabled with a green gate.
ADMA2 is gated on `CAP_ADMA2` alone — a runtime fact this boot's controller reports —
and never on a build-time switch, so nobody has to remember to turn it on and nobody
can turn it off to make a log look better.

Every hardware wait is bounded in the same rdtsc units milestone 2 established:
`DATA_TIMEOUT_MS` (200 ms) per PIO block, `DATA_TIMEOUT_MS + 2 ms × count` for an
ADMA2 completion (≤ 328 ms at the 64-block chunk bound), and `CMD_TIMEOUT_MS` /
`RESET_TIMEOUT_MS` inside CMD12 and `reset_cmd_dat`. No unbounded spin is added
anywhere.

**Still out of scope, deliberately: block-layer registration.** `drivers::block`'s x86
path still has no backend selector, so a card published into the global
`BLOCK_DEVICE` would silently contend with the USB stick for that slot. Milestone 3
stops at `read_blocks_512` as a module-public API, exactly as milestone 2 stopped at
`read_block_512`. A faster read path is not a reason to claim a global another driver
is already using; that is its own arc.

---

## 8. Milestone 4a (SDHC-4a) — the first write to a CARD

Milestones 1–3 wrote only the **controller**: memory decode, a reset, bus power, the
clock divider, Host Control 1, Bus Master, and the command/transfer-mode registers.
The medium was untouched end to end, which is why `arch/x86_64/pci.rs:638` still calls
the probe "the read-only SDHC census". Milestone 4a is the first build of this kernel
in which a byte can reach the card.

It adds exactly **one primitive** — `write_block_512`, a polled single-block CMD24 —
plus a boot self-test that exercises it against a sector the driver has *proven* is
empty. Multi-block CMD25, block-layer registration and any filesystem write are 4b/4c.

> **✅ The healthy path is METAL-CONFIRMED as of Boot AD, 2026-08-07 — see §8.11.** Every
> error leg remains QEMU-only or unexercised, and §8.9's named gaps are unchanged.

### 8.1 PIO, not the ADMA2 engine that is already sitting there

Milestone 3 left a working, A/B-verified ADMA2 engine in this driver, and 4a does not
use it. Four reasons, in the order that decides it:

1. **The file's own DMA law does not hold in the write direction.** `sdhc.rs`'s scope
   limits say DMA "lands only in driver-owned memory … a DMA write that straggles in
   after a transfer was declared timed out therefore lands somewhere harmless,
   forever." That protection is a property of the **bounce buffer**, and the bounce
   buffer protects **host memory**. Reverse the direction and the engine no longer
   writes host memory — it reads host memory and writes **the card**. A descriptor the
   engine is still walking when the driver declares a timeout lands on the medium, and
   no bounce buffer can make that harmless, because the medium is the thing being
   protected. The one DMA law this driver has is silent exactly where a write needs it.
2. **An armed engine cannot be recalled; a PIO write can.** Nothing is committed until
   the controller has taken all 128 words and raised Transfer Complete, so every
   failure before that point is a write that never happened.
3. **Layering — the argument §7 already made and won.** Milestone 3a added CMD18
   "still on PIO, so new COMMAND semantics are proved … with no new risk surface at
   all". CMD24 is new command semantics *and* a new direction, and `verify_adma_ab`
   has only ever proved the engine in the **read** direction. Putting the first card
   write on an unproved DMA direction would leave "write semantics" and "DMA write
   direction" jointly suspect.
4. **There is nothing to win.** One block is 128 uncached word writes — tens of
   microseconds — against a card programming time in milliseconds (why
   `PROG_BUSY_TIMEOUT_MS` is 500). A single-block write is programming-bound, not
   bus-bound. CMD25 is where DMA starts to pay; that is 4b's argument to make, with a
   proved CMD24 underneath it.

### 8.2 The ladder

`drivers::emmc2::write_block_512` (emmc2.rs:706-786), the ladder the Pi has already
run on real silicon, mirrored step for step:

| step | what | bound |
| :-- | :-- | :-- |
| W1C status, Block Size 512, Block Count 1, Transfer Mode | `TM_BLOCK_COUNT_EN` only — **`TM_DIR_READ` omitted** is what makes it a write; there is no positive "write" bit | — |
| CMD24 WRITE_SINGLE_BLOCK | R1, CRC + index check, data present | `CMD_TIMEOUT_MS` x2 |
| `r1_check` **before a byte is pushed** | the card's own verdict (WP_VIOLATION, OUT_OF_RANGE, CARD_IS_LOCKED) — a card that rejected CMD24 never accepts the FIFO words | — |
| Buffer **Write** Ready (bit 4, not the read path's bit 5) | then push exactly 128 little-endian words; short buffers zero-padded | `DATA_TIMEOUT_MS` |
| Transfer Complete | the block is off the FIFO | `DATA_TIMEOUT_MS` |
| **programming busy** — wait for Command Inhibit (DAT) to clear | the card holds DAT0 low while it burns flash; `send_command`'s own 100 ms entry wait is too short for a legal 250 ms busy | `PROG_BUSY_TIMEOUT_MS` (500) |
| CMD13 SEND_STATUS | programming-phase failures (CARD_ECC_FAILED, generic ERROR, WP_ERASE_SKIP) are reported by **no** controller interrupt — only by a later SEND_STATUS | `CMD_TIMEOUT_MS` x2 |

Two deltas from the emmc2 twin, both this file's own established discipline:

* **failed data phases close the CARD's side** with `abort_data_transfer` (CMD12 +
  `reset_cmd_dat`), not just the host's. A write aborted mid-FIFO leaves the card in
  `rcv`, and the next command issued to a card in `rcv` is rejected for a reason that
  has nothing to do with that command. emmc2 returns without it.
* **the CMD13 verdict checks CURRENT_STATE**, not only `R1_ERROR_MASK`. `prg` is not
  an error bit: a card still programming answers CMD13 with a clean R1 whose state
  field reads `prg`, and a check that only masks for errors reads that as success.

### 8.3 Four gates, outermost first

| # | gate | refuses when | witness |
| :-- | :-- | :-- | :-- |
| 1 | **build** — `#[cfg(feature = "sdw")]` on `write_block_512` | always, unless `UNAOS_SDW=1` | `armed=0` on the `w1` line |
| 2 | **physical switch** — Present State bit 19, *inverted* (1 = write ENABLED), re-read at the write | the slider says LOCKED | `reason=wp-switch` |
| 3 | **the card's CSD** — `PERM_WRITE_PROTECT` (CSD[13]), `TMP_WRITE_PROTECT` (CSD[12]) | the card declares itself read-only | `reason=csd-perm-wp` / `csd-tmp-wp` |
| 4 | **blank-sector proof** — the scratch sector is read first | it is neither all-zero nor already carrying this driver's marker | `reason=nonblank` |

Gate 1 is compile-time rather than a runtime branch precisely so the claim is
checkable from the artifact: a default build contains **no** `[sdhc-w]` string and no
CMD24 command word (verified — 0 occurrences disarmed, 13 armed).

`WP_GRP_ENABLE` (CSD[31]) is decoded and printed but **not** gated on: it governs
CMD28/CMD29 group protection, and this milestone sends neither. A bit that governs
commands nobody sends cannot refuse anything.

### 8.4 The self-test, and why it is safe under a power cut

The shape is `arch::aarch64::sdmmc_tegra`'s ORIN-SDMMC-2 paranoia ladder
(sdmmc_tegra.rs:740-845) — pick a scratch sector, stash it, write a stamped pattern,
verify, restore, verify the restore — plus **two checks that precedent does not make**:

* **`inside-partition-N`.** ORIN-SDMMC-2 picks the card's last LBA and refuses only
  when sector 0 is GPT (because the backup GPT header lives there). It never checks
  whether that last LBA falls inside a declared **MBR** partition — which on any card
  partitioned "use the rest of the disk", the default of every partitioning tool, it
  does. 4a refuses.
* **`nonblank`.** Every other check reasons from a **table**, and a partition table is
  a claim about the disk written by software that is not running now: it can be stale,
  damaged, or a lie. This one reasons from the sector itself. Whatever the table says,
  512 zero bytes are 512 zero bytes.

Gate 4 is what makes the stash/restore window harmless. The ladder is exposed between
the pattern write and the verified restore, and a power cut in that window strands the
pattern on the card — but the sector was **proven empty first**, so the only thing a
cut can strand is this driver's own labelled pattern where zeros used to be. The
pattern carries `UNAOS-SDHC4A-SCRATCH`, so a stranded sector is self-identifying, and
`sdw_blank` accepts "already ours" as writable — one interrupted test does not
permanently disqualify the sector.

A consequence worth stating: because the stash is provably 512 zeros or the driver's
own marker, there is **nothing worth dumping** if a restore fails. ORIN-SDMMC-2 dumps
its stash as 32 lines of hex precisely because its stash may hold real data; 4a omits
the dump, and that omission is a *consequence* of gate 4, not a shortcut around it.

The restore is also a **second write with different content, verified** — a ladder that
wrote once could have been lucky; one that writes twice and verifies both has shown
the path is repeatable.

### 8.5 The witness

Exactly one line per boot on which a card was identified, whatever happens:

```
:: sdhc: w1 armed={0|1} lba={n|NONE} wp_sw={0|1} csd_perm={0|1} csd_tmp={0|1}
   class={?|GPT|MBR|MBR-empty|unpartitioned} blank={?|0|1}
   verify={IDENTICAL|MISMATCH|DRYRUN|FAILED|UNREADABLE|SKIPPED}
   restore={IDENTICAL|MISMATCH|REWRITTEN|REWRITE-FAILED|FAILED|UNREADABLE|SKIPPED}
   reason={...} -> {PASS|REFUSED|DRYRUN|FAIL} ::
```

`verify=`/`restore=` read `SKIPPED` on every path that did not reach them — never
silently omitted — so the line's **absence** means one thing only: the ladder never ran
(no controller, no card, or bring-up stopped earlier).

**No field reports a value the boot did not measure.** Two of them earn that the hard
way, and both were caught by adversarial review of the first draft:

* **`blank=` is `?`, not `0`, on every path that returns before the scratch sector is
  read** — rungs 1–6. It was a `u8` and those rungs passed a literal `0`, so a
  `reason=inside-partition-0` refusal asserted *"this sector holds bytes we did not put
  there"* about a sector nobody had read. `blank=0` now appears on exactly one line, the
  `nonblank` refusal, where it is a measurement taken by `sdw_blank`. `blank=1` appears
  only after that same call returned true.
* **`restore=IDENTICAL` means byte-compared equal, and nothing else.** The happy path
  reads the restored sector back and runs `first_difference`; the three armed FAIL paths
  re-write the stash and return without reading anything, and they now say **`REWRITTEN`**
  (the write call returned `Ok`) or **`REWRITE-FAILED`**. The same token used to carry
  both meanings, and it did so precisely on the paths where the card's state is most in
  doubt. The FAIL paths deliberately do **not** read back: a card that has just failed a
  data phase is the worst place to spend two more commands, so the ladder reports what it
  knows and names the difference instead of manufacturing a comparison.

`class=?` likewise means sector 0 was never read (rungs 1–3), not "no partition table".

**Everything except the write itself is unconditional.** The picker, all five refusals,
the stash read and this line compile and run on every boot, armed or not. A disarmed
boot prints `armed=0 ... -> DRYRUN` *together with the LBA it would have written*, so
"would arming this build write, and where" is answered by a boot that writes nothing.
That is also why `armed=` is on the wire: it is the field that catches a knob wired
into `arroyo` but not into `builder/src/main.rs` — the x86 ESP carries the **builder's**
kernel, and WXN-M3b lost a bench boot to exactly that omission.

The unconditional half costs two CMD17s on a boot that already issues thirty-odd
through `verify_read` / `verify_multiblock` / `verify_adma_ab`.

### 8.6 QEMU coverage — real, and better than expected

`builder/src/main.rs:702-721` already attaches `sdhci-pci` + a **blank 16 MiB
`sd-card`** by default (`UNAOS_NOSDHCI=1` opts out), so unlike the aarch64 SDMMC arc —
which has no QEMU model at all and prints a compiled-present-only line — 4a's write
path **executes in the regression suite**. The emulated card is unpartitioned and
blank, so every gate passes and the ladder runs end to end.

Three runs, `./arroyo test 60`, all RC=0, no `EXCEPTION`, no `panicked at`, no `-> FAIL`:

| run | knobs | `w1` verdict | `PASS` lines |
| :-- | :-- | :-- | :-- |
| dry run | — | `armed=0 lba=32767 wp_sw=1 csd_perm=0 csd_tmp=0 class=unpartitioned blank=1 verify=DRYRUN restore=SKIPPED reason=would-write -> DRYRUN` | 36 |
| armed | `UNAOS_SDW=1` | `armed=1 lba=32767 ... class=unpartitioned blank=1 verify=IDENTICAL restore=IDENTICAL reason=none -> PASS` | 37 (36 + the `w1` PASS) |
| armed, poisoned scratch | `UNAOS_SDW=1` | `armed=1 lba=32767 ... class=unpartitioned blank=0 verify=SKIPPED restore=SKIPPED reason=nonblank -> REFUSED` | 36 |

(`PASS` counted as `awk '/-> PASS|result=PASS/'` over the serial log. The absolute
number depends on the predicate; the load-bearing part is the **delta of exactly +1**
between the disarmed and armed runs, which is the `w1` line itself.)

The third run is the instrument-can-fail control: four bytes (`DE AD BE EF`) were
written into the last sector of `target/sdcard.img` **on the host**, and the ladder
refused. Host-side `sha256sum` of the card image was byte-identical across the armed
PASS run (`080acf35…643e`), and the poison bytes survived the refusal untouched
(`df14e0aa…49f4`). *Honest limit:* an unchanged hash across the PASS run is consistent
with both "written and correctly restored" and "never persisted to the backing file" —
the restore puts the sector back to zeros either way. The guest's own
`verify=IDENTICAL`, taken through a fresh CMD17, is the evidence that the pattern
reached the card model.

Two further controls synthesise a partition table into sector 0 of the same 16 MiB
image, and are the runs that exercise the refusals the blank default cannot reach:

| control | card shape | `w1` verdict |
| :-- | :-- | :-- |
| MBR, whole-disk | one `0x0c` entry `start=2048 count=30720`, `end == num_blocks` — the bench card's exact shape | `class=MBR blank=? verify=SKIPPED restore=SKIPPED reason=inside-partition-0 -> REFUSED` |
| protective MBR + backup header | one `0xEE` entry, `EFI PART` written at LBA 32767 | `lba=NONE class=GPT blank=? … reason=gpt -> REFUSED`, backup header byte-intact afterwards |

Both are also the demonstration that `blank=?` is real: each of these paths returns
before the scratch sector is read, and each used to print `blank=0` — a measurement
that had not been taken. On the first control's card, LBA 32767 is 512 zero bytes, so
`blank=0` was not merely unmeasured but wrong.

What QEMU cannot reach: silicon timing (Buffer-Write-Ready latency, real DAT0
programming-busy — QEMU deasserts busy instantly, so `PROG_BUSY_TIMEOUT_MS` and the
CMD13 `prg` check are never exercised there), the write-protect **switch** (the
emulated card reports write-enabled), and both CSD write-protect bits (both read 0).
Gates 2 and 3 are therefore **metal-only** and currently unfired.

### 8.7 Knobs

`UNAOS_SDW=1` -> cargo feature `sdw`. Wired in **both** `arroyo` and
`builder/src/main.rs` — the x86 ESP carries the builder's kernel, so a knob mapped in
only one of them ships the feature disabled while the operator believes it is armed.
For a *write* arm that is the most consequential version of that bug in the tree.

`sdw` rides `arm_features`'s strip list alongside `smolnet` and `kbdwit`:
`drivers/sdhc.rs` is reached only from `arch/x86_64/pci.rs`, so the feature emits no
aarch64 code, and stripping it keeps every aarch64 media hash byte-identical whichever
way the x86 write arm points. It is also carried on the `x86-all` check leg — its gate
is a real `#[cfg]`, so without a leg that enables it the entire CMD24 ladder would be
type-checked by nothing.

### 8.8 What 4b/4c still need

* **Block-layer registration.** `drivers::block`'s `BACKEND` selector
  (block.rs:27-33) is compiled `all(target_arch = "aarch64", feature = "baremetal")`,
  so x86 has no selector to register with; `publish_usb_geometry` claims the global
  `BLOCK_DEVICE` unconditionally there (block.rs:317-320). Giving x86 the selector is
  4b's content — named here, not designed here.
* **The FAT single-writer hazard.** `flight_recorder.rs:39` documents SINGLE FAT
  WRITER — the flush reserves `/UNAOS.LOG` once and then writes **in place**. A second
  writable backend appearing on x86 interacts with that reservation, and the
  interaction must be settled before any filesystem write is routed to the card.
* **A GPT-aware scratch picker.** A GPT header declares `FirstUsableLBA`, and the gap
  below it is unallocated by the disk's own account — which would give a GPT card a
  provably-safe scratch region instead of 4a's blanket refusal.
* **Multi-block CMD25**, at which point the ADMA2 write direction becomes worth its
  risk — with a proved CMD24 underneath it.

### 8.9 Named gaps in 4a's protection, carried into 4b

These are gaps in the *gates*, not open questions about the code. Each one is a thing
4a does not protect against, stated here so 4b inherits a list rather than a surprise.

* **GPT is a heuristic, not a reading.** `sector0_survey` sets `class=GPT` from one
  fact: a partition entry of type `0xEE`. The GPT header at LBA 1 is never read. A GPT
  disk with a **hybrid MBR** — an Apple idiom, and the bench machine is a 2012 rMBP —
  or with a rewritten or damaged protective MBR classifies as `MBR` or `Unpartitioned`,
  and its last LBA (the **backup GPT header**) becomes a scratch candidate. Gate 4
  backstops it by content and was proven to do so in QEMU (a hybrid-MBR card with a
  real `EFI PART` at the last LBA refused with `reason=nonblank`, header byte-intact) —
  but the gate that fires is not the gate that was designed to fire. **4b: one extra
  CMD17 reading the `EFI PART` signature at LBA 1 makes rung 4 mean what it says.**
* **A picker that moves off the last LBA loses that backstop.** The backup GPT *entry
  array* occupies the 32 LBAs below the last, and on a sparse table those sectors are
  largely **zero** — so `sdw_blank` would wave them through. Any 4b picker that walks
  down from the end of the disk must read the GPT header first; the `nonblank` content
  check will not catch it a second time.
* **`Unpartitioned` includes a live superfloppy.** `Sector0Class`'s own doc comment
  concedes it: no `0x55AA` signature means "unpartitioned, **or a filesystem starting
  at LBA 0**". A superfloppy card gets **zero** table-based protection — `sector0_survey`
  finds no signature and no extents, and rung 5 has nothing to refuse with. Gate 4 is
  the only thing between the ladder and the last sector of a live filesystem. This is
  also the *only* class the QEMU PASS run exercises (the blank 16 MiB image is
  `class=unpartitioned`), so the one path the suite proves is the path with the least
  table-based protection. **4b: probe for a filesystem at LBA 0 (FAT BPB, ext superblock
  at 1024) before treating "no partition table" as "no owner".**
* **The only two classes that can ever write** are, therefore: MBR/MBR-empty where the
  last LBA falls outside all four extents (a card whose partitioning tool left
  end-of-disk alignment slack — genuinely unallocated on MBR), and `Unpartitioned`.
  Every other class refuses.
* **A systematic wrong-LBA write is ungated.** The pattern write, the verify read, the
  restore write and the restore read all share the `lba_arg` computation, so an
  addressing error that is *consistent* is invisible to the verify: every step agrees
  with every other step and the line reports `verify=IDENTICAL restore=IDENTICAL ->
  PASS` while the bytes sit at an address nobody looked at. The stamped LBA at pattern
  bytes 32..40 catches a one-off slip, not a systematic one. `lba_arg` mirrors
  `read_block_512`'s logic, which is metal-proven on the Pi's eMMC and in QEMU — but
  this driver's read path has never identified a card on x86 metal (§8.10), so on
  `sdhc.rs` the computation is unproven. **This is why the write arm must not fly on the
  same boot as the CMD8 fix:** identification must land first and the card must be
  characterised, so that an armed flight has something to disagree with it.

### 8.10 What a metal boot on the bench rMBP actually prints today

> **SUPERSEDED IN PART by Boot AC (2026-08-07) — see §9.11.** The first and last bullets
> below were written while CMD8 still refused this card. §9 fixed that, and on Boot AC the
> card **was** identified and the `w1` line **did** print (`armed=0 lba=60799 wp_sw=1
> csd_perm=0 csd_tmp=0 class=MBR blank=1 … reason=would-write -> DRYRUN`). Concretely: the
> "no capture in which identification succeeded" claim is now false, the internal-slot card
> is no longer uncharacterised, and it is no longer protected by the CMD8 failure — the
> `sdw` build gate is the whole of its protection. The unarmed reconnaissance boot the
> first bullet called *uninformative* turned out to be the most informative boot this
> driver has had, once identification could reach it. The middle two bullets — about the
> boot medium and the boot card's MBR — stand unchanged. **The last bullet was then taken
> deliberately: Boot AD armed `sdw` and the ladder ran to a verified restore — see §8.11.**

Recorded because the first draft of this milestone assumed the opposite, and the
assumption was falsified by captures that already existed.

* **The `w1` line will not appear at all.** `bring_up` returns at the
  `let Some(mut card) = identify(...) else { return false }` guard, before
  `write_selftest(num_blocks)` is ever called. `identify()` dies at CMD8 —
  `cmd8 send-if-cond FAILED int=0x00018000 (cmd-timeout)` — in **every** rMBP metal
  capture in which the internal slot held a card (GR11, GR12, GR13, s61, s62, s66, and
  the two most recent GR20 boots). There is no capture in which identification
  succeeded. `CARD` stays `None`, `card_csd_write_protect()` returns `None`, and even a
  reached `write_selftest` would return without printing. An unarmed reconnaissance
  boot is *possible* and *uninformative*: it costs nothing and reports nothing.
* **The boot medium is not on this driver's bus.** The `UNAOS-X86` card reaches the
  kernel as `xHCI: Disk 'Generic-' 'USB3.0 CRW   -SD'` — a USB card reader on the
  xHCI/BOT stack. `sdhc.rs` drives PCI function `3:0.1 14e4:16bc` only. It is
  architecturally incapable of writing the boot medium, armed or not.
* **The boot card is MBR, and its last LBA is inside partition 0.** The same boot
  prints `PART: mbr ... type=0x0b start=2048 count=124733440 end=124735488 ACCEPT` with
  `protective=0` and `dev_blocks=124735488`. `end == dev_blocks`, so `num_blocks-1`
  falls inside the extent and rung 5 would refuse with `inside-partition-0` — before the
  stash read and before any CMD24. (Reproduced in QEMU on a synthesised card of exactly
  that shape.) The card is **not** GPT; the GPT refusal was never the operative risk.
* **The residual risk is the card in the internal SDXC slot.** `card-inserted=1
  cd-pin=1` on every recent boot; its contents and layout are unknown to anyone, and it
  is the only medium `sdhc.rs` can ever reach. Today it is protected solely by the CMD8
  failure. When a future arc fixes CMD8, this ladder runs against an uncharacterised
  card with gates 4 and 5 as the only defence — which is the second half of the
  argument in §8.9's last bullet.

### 8.11 ✅ METAL-CONFIRMED — Boot AD, bench rMBP, 2026-08-07 (first armed flight)

Tip `3f8f60c5`, capture `rmbp-gr16-s73`, slice
`~/unaos-bench/scratch/gr20/bootAD-slice.log`, pace record
[`bootpace.md §10n`](../01_BOOT_HAL/bootpace.md). Gates: mbench **28/28 required, 0
forbidden**; `serial-analyzer --wxn` **exit 0**. Read the capture with `awk`, not `grep`.

**A byte from this kernel has now reached a card.** The single passenger vs Boot AC (§9.11)
is gate 1 — the `sdw` build feature — armed. The kernel is otherwise Boot AC's build, so the
ladder ran against a card that had already been characterised by a boot that wrote nothing:

```
:: sdhc: w1 armed=1 lba=60799 wp_sw=1 csd_perm=0 csd_tmp=0 class=MBR blank=1
   verify=IDENTICAL restore=IDENTICAL reason=none -> PASS ::
```

Every gate reads the same measured value Boot AC's dry run reported (`wp_sw=1`,
`csd_perm=0 csd_tmp=0`, `class=MBR`, `blank=1`, LBA 60799 four blocks past partition 0's
`end=60795`); only `reason=would-write` is gone, which is exactly the one field that named
gate 1. §8.5's design goal — that a disarmed boot answers "would arming this build write, and
where" — is what made this an evidence-based decision rather than an experiment.

**Both `IDENTICAL`s are byte-compares, in §8.5's strict sense.** `verify=IDENTICAL` is the
stamped `UNAOS-SDHC4A-SCRATCH` pattern read back off the medium and run through
`first_difference`; `restore=IDENTICAL` is the stash written back and *re-read and compared*,
not the `REWRITTEN` token the armed FAIL paths use for a re-write nobody read back. So §8.4's
"the restore is a second write with different content, verified" held: the path wrote twice
and verified both, and the card is provably in the state it was found in.

**The card is unchanged where identification can see it.** Boots AE and AF re-ran the whole
of §9 against the same card after the write, and the raw registers are identical to the word
across all four boots (AC, AD, AE, AF) — three of them post-write:

```
[sdhc] cid mid=0x01 oid=PA pnm=S032B prv=4.5 psn=0x02465bbc mdt=2008-04
[sdhc] cmd9 csd raw=[0xff164000,0xdaf6d9cf,0x32135981,0x00005d01]
```

The self-test also passed line-identically on Boots AE and AF, so the armed ladder has now
flown three times. It is a regression floor item, not a milestone.

**Cost.** `GPACE … sdhc=327ms` against Boot AC's 293, `gui` 2498 → 2533, every other pace
lane unchanged. The lane delta is +34 ms, and the wall gap between the last pre-write line
(`[sdhc-ab] verdict`, 2482 ms) and the `w1` line (2518 ms) is 36 ms with nothing printed in
between; ACMD41 ran 397 polls here against Boot AC's 400, which is the ~2 ms of noise between
the two readings. **The whole stash/write/verify/restore/verify ladder costs 34–36 ms.**

**What this does and does not close.** §8.9's named gaps are unchanged — they are properties
of the design, not of this flight. What is now metal-proven is the healthy path: CMD24,
`r1_check` before the FIFO, Buffer Write Ready, Transfer Complete, the programming-busy wait
on Command Inhibit (DAT), and CMD13 with the CURRENT_STATE check, end to end against a real
card on a real controller. **Every error leg remains QEMU-only or unexercised** (§8.6's
coverage stands), and the fact that this ladder passes says nothing about how it fails.
4b/4c (§8.8) are untouched.

---

## 9. Pre-v2.00 (v1.x) card identification

### 9.1 The defect

Until this change the driver could not identify a **pre-v2.00 SD card at all**, on any
machine, on every boot. `identify` issued CMD8 SEND_IF_COND and treated *any* failure —
including a bare command timeout — as terminal:

```
[sdhc] cmd8 send-if-cond FAILED int=0x00018000 (cmd-timeout) — card is pre-v2.00 or
       absent; this milestone identifies v2.00+ cards only
```

That is the exact line the bench rMBP printed, and the card in its internal slot is a
genuine v1.x part: Panasonic `S032B`, manufactured 04/2008, SCR `00a5000033f00008`
(SD_SPEC = 0 ⇒ Physical Layer v1.0–1.01), CSD `005d0132135981daf6d9cfff16400000`
(CSD_STRUCTURE = 0b00 ⇒ v1.0, Standard Capacity), OCR `0x00300000` (CCS clear).

### 9.2 Why the timeout is the answer, not the failure

**CMD8 was introduced by SD Physical Layer specification 2.00.** A v1.0/v1.01 card does
not implement it and is *defined* not to respond. The spec's own card-initialisation
flow (§4.2.2) uses that silence as the discriminator: no response to CMD8 ⇒ "Ver1.X SD
Memory Card" ⇒ continue with ACMD41 and **HCS = 0**. The hardware was fine, the card was
fine, and the driver was throwing away the spec's detection method as if it were an error.

### 9.3 The three CMD8 outcomes, kept distinct

| Outcome | Meaning | Action |
|---|---|---|
| **Bare** command timeout — error half (bits 31:16) equal to bit 16 **alone** | The card drove nothing. By definition pre-v2.00. | Continue on the v1.x branch, ACMD41 HCS=0 |
| Any **other** error-half word — CRC, index or end-bit alone, a CMD line that never went idle, **or** a timeout with any other error bit set alongside it | The card answered and the answer did not survive the bus, the command never went out, or the bus faulted. | Stop — this is *not* the v1.x signature and is not made into one |
| Response with a **mismatched echo** | The card is v2.00+ (it answered) but garbled its own echo. | Stop, unchanged from before |

The predicate for the first arm is written out, because "the timeout bit is set" and "the
timeout bit is the only error bit set" are **different tests** and only the second one means
what this section claims:

```rust
Err(int) if int & (INT_ERR_ANY & !INT_ERROR_SUMMARY) == INT_ERR_CMD_TIMEOUT => …
```

`INT_ERR_ANY = INT_ERROR_SUMMARY | 0xFFFF_0000`, so masking the summary bit out leaves exactly
the error half; the summary bit is excluded because it is set for *any* error and therefore
discriminates nothing. The stricter test is required, not cosmetic: **SDHCI 3.00 §2.2.17
defines Command Timeout Error = 1 together with Command CRC Error = 1 as CMD Line Conflict** —
the host and the card drove the CMD line simultaneously. That is a bus fault and carries no
information about the card's generation, so `int = 0x00038000` (summary | timeout | CRC) must
take the *second* row, not the first. An earlier revision of this arm tested only
`int & INT_ERR_CMD_TIMEOUT != 0`, which would have classified a line conflict as a v1.x card
and made the §9.8 witness print `v1.x` about a generation it never determined.

Only the first arm is new. Nothing weakens: a corrupt bus still stops the ladder, and the two
worlds print different lines naming different evidence — both lines carry the raw `int` word,
which matters here because `int_error_name` tests the timeout bit first and so names a line
conflict `cmd-timeout` as well. The classification is made on the word, not on the name.

The bench card's captured `int = 0x00018000` decodes against this file's own constants as
`INT_ERROR_SUMMARY` (bit 15, the read-only "some error bit is set" summary) `| INT_ERR_CMD_TIMEOUT`
(bit 16). Its error half is `0x0001_0000` — bit 16 alone — so it **is** bare and still classifies
v1.x under the stricter predicate.

### 9.4 HCS is chosen, not assumed

ACMD41's argument was hard-coded `0x40FF8000` — HCS=1 plus the 2.7–3.6 V window. It is
now `ACMD41_OCR_WINDOW` with `ACMD41_HCS` added **only for a card that answered CMD8**.
The spec requires HCS=0 when CMD8 went unanswered: CMD8 and high capacity arrived
together in 2.00, so a card that implements neither is not required to tolerate the bit,
and a card that rejects it never leaves idle state. The chosen argument and the resulting
HCS are both printed on the ACMD41 line, so the log says which was sent.

One consequence worth knowing before anyone tightens the loop: on the v1.x path the
**first CMD55's R1 legitimately carries ILLEGAL_COMMAND (bit 22)**, because the SD spec
reports an unrecognised command in the status of the *next* command — and CMD8 was, by
construction, unrecognised. The driver does not `r1_check` CMD55; adding one there would
convict every v1.x card of the very thing that identified it. The comment in `identify`
says so at the call site.

### 9.5 Everything after the fork is shared

CMD2, CMD3, CMD9, CMD7, CMD16, the CSD decode, the CCS↔CSD cross-check (§6.4) and the
clock step are literally the same code for both generations — the divergence is the CMD8
arm and one argument bit. A v1.x card is therefore exercised by every witness a v2.00+
card is, including §6.5's three claims and §7.3's A/B verdict.

### 9.6 Byte addressing — already correct, now proven

SDSC is **byte-addressed**: CMD17/CMD18 take a byte offset, so an LBA must be multiplied
by 512. Getting this wrong reads the wrong sectors *silently*. The driver already did it
correctly — `read_block_512` and `lba_arg` (which serves the multi-block PIO path and the
ADMA2 path) both multiply for `block_addressing == false` and bound the result against
the 32-bit Argument register instead of truncating. **No change was needed, and none was
made.**

What was missing was proof. The gate's QEMU card is blank, so `verify lba1
differs-from-lba0` read 0 and no MBR cross-check was available — a byte/block mix-up
would have been invisible. Re-running against a **patterned** 16 MiB card (every sector
stamped with its own LBA, plus a real MBR) with the fingerprints computed independently
on the host:

| Witness | Predicted on the host | Printed by the driver |
|---|---|---|
| `lba0 fnv` | `0x687c435c3b908694` | `0x687c435c3b908694` |
| `lba1 fnv` | `0x6469225a013f72a5` | `0x6469225a013f72a5` |
| 8-block window fnv | `0xc7a291cdf6c836fa` | `0xc7a291cdf6c836fa` |
| MBR p0 `start=2048 count=30720 end=32768` vs capacity 32768 | fits | `fits-capacity=1` |

All three read paths (CMD17 PIO, CMD18 PIO, ADMA2) land on the addressed sector of a
byte-addressed card. That is ground truth, not two runs of the same code agreeing.

**There is a fourth caller of `lba_arg`, and it is a write.** On the trunk this arc now sits
on, SDHC-4a's `write_block_512` computes its argument through the *same* helper (`let arg =
lba_arg(card, lba)?`), so the ×512 above is the multiply an SDSC write uses as well — the
write path did not grow its own addressing. §8 owns that primitive; what belongs here is that
the byte-addressed argument is proven for it too, and that the proof needed a different
fixture than the one above.

The read fixtures cannot falsify the *write*: the self-test verifies by reading back through
`lba_arg`, so a systematic addressing error would be invisible — both halves would agree on
the same wrong sector. On the blank QEMU card it is worse, because every sector is identical
and any offset looks correct. The fixture that breaks the symmetry is
**patterned-except-last**: a 16 MiB card in which every sector is uniquely stamped from its own
LBA *except* the last, which is all zeros, so the card has exactly one blank sector (LBA
32767). The self-test's own rung 7 then becomes the discriminator, with no new instrument —
if the multiply is present it reads LBA 32767, finds it blank and proceeds to `PASS`; if the
multiply were missing, argument 32767 would land on byte offset 32767 = sector 63, which is
patterned, and the ladder would refuse with `blank=0 reason=nonblank`. QEMU printed
`blank=1 … verify=IDENTICAL restore=IDENTICAL reason=none -> PASS`, and the card image was
byte-identical afterward, so the write landed on the one sector the read had proven it was
addressing and touched none of the other 32 767 identifiable sectors. QEMU's card is CCS=0,
so the branch that executed is `lba_arg`'s `else` — the multiply itself.

### 9.7 Capacity from CSD v1.0

CSD v1.0 computes capacity from **three** fields, not v2.0's single `C_SIZE`:

```
blocks = (C_SIZE + 1) · 2^(C_SIZE_MULT + 2) · 2^READ_BL_LEN / 512
         C_SIZE      = CSD[73:62]   (12 bits)
         C_SIZE_MULT = CSD[49:47]   (3 bits)
         READ_BL_LEN = CSD[83:80]   (4 bits)
```

This code existed but was **unreachable on any v1.x card**, because CMD8 stopped the
ladder before CMD9. It is reached now. For the bench card's
`005d0132135981daf6d9cfff16400000`: `C_SIZE = 1899`, `C_SIZE_MULT = 3`,
`READ_BL_LEN = 9` ⇒ `1900 · 32 · 512 = 31 129 600` bytes = **60 800 blocks = 29 MiB**
(29.7 MiB / 31.1 MB — the same number the host reports).

The decode line now prints the fields, the derived block length and the formula, and
names a `READ_BL_LEN` outside the spec's legal 9–11 as a **suspect unpack** rather than
using it silently.

That warning is a warning, not an enforcement, and the earlier wording of this paragraph
implied otherwise. The downstream CMD16 SET_BLOCKLEN 512 backs it up in only two of the three
cases:

| `READ_BL_LEN` | `READ_BL_PARTIAL` | CMD16 SET_BLOCKLEN 512 | Effect |
|---|---|---|---|
| < 9 | either | rejected — 512 exceeds the card's maximum block length | `r1_check` stops the ladder |
| > 9 | 0 | rejected with BLOCK_LEN_ERROR | `r1_check` stops the ladder |
| > 9 | **1** | **accepted** — 512 is a legal *partial* block | **nothing refuses the card**; the inflated `num_blocks` is published to `card_num_blocks()` with only the SUSPECT line behind it |

The third row is the live case, not the hypothetical one: the bench card reads
`READ_BL_PARTIAL = 1`. The SUSPECT line therefore prints `read_bl_partial=` and says which of
the two worlds the card is in — whether CMD16 is about to stop the ladder, or whether the
capacity is being published on a warning alone. The write ladder is protected in the third row
for an unrelated reason: its scratch LBA is `num_blocks - 1`, so an inflated count puts it past
the end of the card and §8's rung 6 refuses it as `scratch-unreadable`.

### 9.8 The witness

One parameterised line, so it can say the other thing:

```
:: sdhc: card v1.x SDSC byte-addressed blocks=60800 size=29 MiB rca=0xNNNN ::
:: sdhc: card v2.00+ SDHC block-addressed blocks=NNNNNNN size=NNNNN MiB rca=0xNNNN ::
```

Every field is measured on that boot: the version from whether CMD8 was answered, the
class and addressing from ACMD41's CCS (cross-checked against the CSD structure), the
block count from the CSD arithmetic, the RCA from CMD3. `size` is floor(blocks·512 /
1 MiB) — a MiB figure, not the decimal MB a host tool prints.

The version field is cross-checked too, against the CSD structure — see §9.10. One
consequence of that check belongs here: **this statement can no longer print `v1.x SDHC
block-addressed`.** `v1.x` implies `csd_structure == 0`, which implies `ccs == false`, which
forces `SDSC` and `byte`. A line that contradicts itself about the card's generation is not
merely unlikely, it is unreachable.

`card_spec_v2()` joins `card_block_addressed()` in the module API. The two are **not**
the same fact: a v2.00+ standard-capacity card is byte-addressed as well.

### 9.9 What QEMU can and cannot test

QEMU **cannot present a pre-v2.00 card.** `qemu-system-x86_64` 10.2.2's `sd-card`
accepts `spec_version` 2 and 3 only; 0, 1 and 4 are rejected outright with
`Invalid SD card Spec version`. Both accepted versions answer CMD8, so **the CMD8-timeout
arm and the HCS=0 argument are metal-only.** Both arms are present in the linked kernel
ELF (`strings`), which proves compiled-and-linked, not reached-at-runtime — **and both were
then reached at runtime on metal, on the first flight: see §9.11.**

§9.10's contradiction check is narrower still: **no card can provoke it**, in QEMU or on the
bench, because it requires the classifier rather than the medium to be wrong. It was fired
under a throwaway forcing build, which §9.10 records in full.

What QEMU *does* cover is everything downstream of the fork, and more than before: its
card is 16 MiB, so it is itself CSD v1.0 / CCS=0 / **byte-addressed**, and the regression
run exercises the shared ladder, the CSD v1.0 arithmetic (`c_size=63 c_size_mult=7
read_bl_len=9 → 32768 blocks = 16 MiB`, matching the image size) and — with the patterned
card of §9.6 — the byte-offset argument on all three read paths. It also prints
`card v2.00+ SDSC byte-addressed`, which is the instrument demonstrating it can say the
other thing.

### 9.10 The CMD8 conclusion is cross-checked against the CSD

§6.4's cross-check validates ACMD41's CCS against the CSD structure version. Until this
change **nothing validated the CMD8 conclusion itself** — `v2_card` was the one field on
§9.8's witness that no second register could contradict, which is exactly the shape of claim
this project treats as unearned.

A second register does contradict it, for free, out of evidence the ladder has already
decoded and printed: **CSD version 2 was introduced by the same spec revision — SD Physical
Layer 2.00 — that introduced CMD8.** A card that did not answer CMD8 cannot hold a v2 CSD, so

```
!v2_card && csd_structure == 1
```

is a self-contradiction, and the driver now says so and stops:

```
[sdhc] CONTRADICTION: cmd8 concluded pre-v2.00 but the csd is structure=1 (v2), and csd v2
       arrived with the SAME spec (2.00) that introduced cmd8 — a card that did not answer
       cmd8 cannot hold a v2 csd. Evidence: v2_card=0 ccs=1 csd_structure=1. One of those two
       reads is wrong and this line cannot say which, so the generation is UNDETERMINED; the
       card is not published (the write self-test runs on every published card); stopping
```

**It is not subsumed by §6.4's check, which passes in precisely this case.** CCS and the CSD
structure agree with each other — both say high capacity — and it is the CMD8 conclusion that
disagrees with both. The witness would then have printed `card v1.x SDHC block-addressed`,
contradicting itself on its own line, behind a cross-check that raised nothing. The realistic
route into that state is a CMD8 answer lost on the bus of a genuine SDHC card; §9.3's
bare-timeout predicate closes the specific SDHCI §2.2.17 CMD Line Conflict word, and this
check is the backstop for every other way the answer could go missing.

**Why it refuses the card instead of overriding `v2_card` with the CSD's verdict.** Both are
defensible readings of which evidence is stronger — the CSD is a CRC-checked positive
measurement, CMD8's silence is an absence — and refusal is the one that keeps the driver
honest:

1. The contradiction proves one of two reads is wrong and does not say **which**. Either
   CMD8's silence was spurious, or the 136-bit CMD9 response is not being unpacked where the
   code thinks it is — and in that second case `csd_structure`, `num_blocks` and the §8
   write-protect bits are all fiction, decoded from the same register read. Overriding names a
   winner by assumption, which is the move this arc exists to stop making.
2. The initialisation already ran down the losing branch: ACMD41 went out with **HCS=0**,
   which the spec does not permit for a high-capacity card. A card that completed power-up
   anyway did something the spec does not describe, and nothing later in the ladder
   re-establishes what state it is in.
3. `bring_up` calls `write_selftest` on **every** `identify()` that returns `Some`. Proceeding
   would hand the write ladder — a live CMD24 once `UNAOS_SDW=1` arms it — a card whose
   generation the driver has just proved it could not determine. A refused card costs one boot
   without SD storage; a wrongly published one costs a sector of somebody's card.
4. Every other unresolved identification in `identify()` stops: the CCS↔CSD mismatch, a CSD
   structure that is neither 0 nor 1, a zero-block capacity, a garbled CMD8 echo. Overriding
   here would make this the single place where the driver publishes a card it has just
   contradicted itself about.

The cost is stated rather than hidden: a genuine v2.00+ card whose CMD8 answer is lost to a
one-off bus event is now refused where the old code would have proceeded with byte addressing
that CCS happens to make correct. That is a card lost to a boot, not data lost to a guess, and
it is a bus that has already misbehaved once on this boot.

**It cannot be provoked by any card, on QEMU or on the bench.** `qemu-system-x86_64`'s
`sd-card` accepts `spec_version` 2 and 3 only and both answer CMD8, so `v2_card` is true in
every QEMU configuration and the contradiction cannot arise from the media; on metal the bench
card is v1.x **and** CSD v1.0, which is the consistent case. Reaching it needs the *classifier*
to be wrong, not the card.

So it was provoked that way, and the line above is transcribed from the run rather than
composed. A throwaway build — one added statement forcing `v2_card = false` after a good CMD8
answer, never committed — against a **4 GiB** QEMU card (CSD v2, CCS=1):

```
[sdhc] cmd8 send-if-cond resp0=0x000001aa echo=0x1aa ok (v2.00+ card)
[sdhc] FIXTURE-NOT-FOR-COMMIT: forcing v2_card=0 to provoke the contradiction check
[sdhc] acmd41 arg=0x00ff8000 hcs=0 ocr=0xc0ffff00 powered-up=1 ccs=1 (block-addressed) after 1 polls
[sdhc] csd v2 c_size=8191 -> blocks=(c_size+1)*1024
[sdhc] CONTRADICTION: … Evidence: v2_card=0 ccs=1 csd_structure=1 … stopping
```

Three things that run establishes. **The §6.4 cross-check is silent** — no `MISMATCH` line —
because CCS and the CSD structure agree with each other and only the CMD8 conclusion dissents,
which is the blind spot this section exists to cover. **The card is not published**: no
`:: sdhc: card … ::` witness and no `w1` self-test line follow, so `bring_up` took the
`identify() == None` path and the write ladder never ran. And the run is a fixture, not a card
defect — the **same 4 GiB card under the unmodified build** identifies normally
(`acmd41 arg=0x40ff8000 hcs=1 … ccs=1`, `:: sdhc: card v2.00+ SDHC block-addressed
blocks=8388608 size=4096 MiB ::`, then `w1 … -> DRYRUN`), so the check discriminates the forced
misclassification and nothing else.

In the shipped build this is a guard whose value is that it is never printed.

### 9.11 ✅ METAL-CONFIRMED — Boot AC, bench rMBP, 2026-08-07 (first flight)

Tip `f94e280c`, capture `rmbp-gr16-s73`, slice
`~/unaos-bench/scratch/gr20/bootAC-slice.log`, pace record
[`bootpace.md §10m`](../01_BOOT_HAL/bootpace.md). Gates: mbench **28/28 required, 0
forbidden**; `serial-analyzer --wxn` **exit 0**. Read the capture with `awk`, not `grep`.

**The fork was taken, on the first flight, on the register word the previous boot refused
on.** Boot AB (the immediately preceding metal boot, same machine, same card) printed
`cmd8 send-if-cond FAILED int=0x00018000 (cmd-timeout) — card is pre-v2.00 or absent` and
returned from `identify()`. Boot AC printed:

```
[sdhc] cmd8 send-if-cond BARE-TIMEOUT int=0x00018000 (cmd-timeout) — error half is bit 16
       alone, no crc/index/end-bit alongside it … Continuing on the v1.x branch with acmd41 HCS=0
[sdhc] acmd41 arg=0x00ff8000 hcs=0 ocr=0x80ff8000 powered-up=1 ccs=0 (byte-addressed) after 400 polls
[sdhc] cid mid=0x01 oid=PA pnm=S032B prv=4.5 psn=0x02465bbc mdt=2008-04
[sdhc] cmd3 resp0=0x5bbc0520 rca=0x5bbc
[sdhc] csd v1 c_size=1899 c_size_mult=3 read_bl_len=9 (512 B) read_bl_partial=1 -> blocks=… = 60800
:: sdhc: card v1.x SDSC byte-addressed blocks=60800 size=29 MiB rca=0x5bbc ::
[sdhc] bdf 3:0.1 CARD IDENTIFIED — 60800 blocks, byte-addressed, csd v1
```

`int=0x00018000` is byte-identical between the two boots. The hardware did not change; §9.3's
predicate did. **No `CONTRADICTION` line (§9.10) and no CCS↔CSD `MISMATCH` line (§6.4)
followed** — both cross-checks were live and both stayed silent, which is the outcome §9.10
predicted for a genuinely consistent card.

**The decode is corroborated by a second, independent stack.** Before the flight the same
card was read on the **host** through sysfs. The kernel negotiated its own CID/CSD/RCA from
the card during its own initialisation, and the two agree item for item:

| fact | host (sysfs) | kernel (Boot AC) |
| :-- | :-- | :-- |
| `manfid` | `0x000001` | `mid=0x01` |
| `name` | `S032B` | `pnm=S032B` |
| `serial` | `0x02465bbc` | `psn=0x02465bbc` |
| `date` | `04/2008` | `mdt=2008-04` |
| `rca` | `0x5bbc` | `rca=0x5bbc` |
| `csd` → `CSD_STRUCTURE` | `005d0132…` ⇒ `0b00` | `csd v1` |
| `scr` → `SD_SPEC` | `00a5000033f00008` ⇒ `0` | pre-v2.00 (CMD8 unanswered) |
| size | `29.7 MB` | `blocks=60800` ⇒ 29 MiB |

Two rows carry more weight than the rest. **The RCA is not a property of the card** — it is a
value assigned during initialisation, and the host and the kernel each assigned their own,
independently, and got the same one. And the **raw CSD reconciles bit-exactly** once the
controller's dropped CRC byte is accounted for: the kernel's
`cmd9 csd raw=[0xff164000,0xdaf6d9cf,0x32135981,0x00005d01]` is precisely the host's
`005d0132135981daf6d9cfff16400000` shifted right eight bits. §9.7's CSD v1.0 arithmetic —
until this boot an argument made on paper against a spec table — now has an independent
witness for its answer.

**The card was read and the reads were checked four ways, then ADMA2 against PIO at three
points including the last block:**

```
[sdhc] read lba0 ok (512 bytes)
[sdhc] verify repeat lba0 fnv=0x9c40b663cd963722 match=1
[sdhc] verify lba1 fnv=0x7da144b97d054b25 differs-from-lba0=1
[sdhc] verify mbr p0 type=0x06 start=63 count=60732 end=60795 fits-capacity=1
[sdhc] verify mbr … partition extents vs CSD capacity 60800 blocks -> all-fit=1
[sdhc-ab] window lba=0 / 30400 / 60792  blocks=8  match=1  first-diff=none
[sdhc-ab] verdict windows=3 match=3/3 — adma2 agrees with the pio control byte-for-byte
```

The `all-fit=1` line is a third-party check the driver did not author: a partition table
written in 2008 by software that is not running now agrees with our CSD capacity *and* our
addressing mode. And the last A/B window ends at LBA 60799, the final block — so §9.6's byte
addressing is proved at the top of the address range, not only near zero.

**The §8 write ladder ran unarmed, and its line is the pre-flight for arming it:**

```
:: sdhc: w1 armed=0 lba=60799 wp_sw=1 csd_perm=0 csd_tmp=0 class=MBR blank=1
   verify=DRYRUN restore=SKIPPED reason=would-write -> DRYRUN ::
```

Every field is measured on this boot, which is what §8.5 built the unconditional half for.
Against §8.3's gate table: gate 2 `wp_sw=1` (Present State bit 19, inverted — the slider says
write-**enabled**), gate 3 `csd_perm=0 csd_tmp=0` (`csd write-protect perm=0 tmp=0
wp-grp-enable=0 -> card-declares-writable`), gate 4 `blank=1` (the scratch sector was read and
is empty). §8.4's `inside-partition-N` rung also passed: partition 0 ends at 60795 and the
scratch LBA is 60799 — four blocks of slack past the table's own end. **`reason=would-write`
means gate 1 is the only refusal, so the `sdw` compile-time feature is now the entirety of
this card's protection**, and an armed boot would run the ladder through a live CMD24 to a
verified restore. That decision is now takeable on measured evidence rather than assumption,
which is exactly what §8.10 said was unavailable while CMD8 refused the card.

**Cost.** `GPACE … sdhc=293ms` against Boot AB's `sdhc=12ms`, with every other pace lane
identical — the +281 ms is the work Boot AB never performed, not a regression. **235 ms of it
is ACMD41 power-up polling** (`after 400 polls`); identification through `CARD IDENTIFIED`
costs 3 ms and the whole read/verify/A-B battery costs 43 ms. The poll cadence, not the
ladder, is what a future pace arc would attack here.

**One instrument note that belongs with this section.** `BARE-TIMEOUT` is a new witness
string, and the bench waker's critical-alert pattern contained the bare token `TIMEOUT ` — so
this healthy boot tripped a critical wake. The pattern is now `[^E-]TIMEOUT `, verified in
both directions (`BARE-TIMEOUT` no longer fires; a genuine `xhci: TIMEOUT` still does).
Recorded here because the cause is this section's text: **adding a witness string changes the
bench's alerting surface**, and a witness that reads like a fault to a regex is a witness that
needs the regex checked.

**Reproduced on three later boots, one of them against a differently-valued CMD8 register.**
Boots AD, AE and AF (§8.11, [`bootpace.md §10n/§10o/§10p`](../01_BOOT_HAL/bootpace.md)) each
identified the same card, with `cid` and `cmd9 csd raw` **byte-identical to Boot AC's** on all
four boots — so the fork is reproducible, not a one-off, and it is unaffected by the §8 write
ladder having run on the three later ones. Boot AE additionally read `int=0x00018100` rather
than `0x00018000`: bit 8 is set in the **normal** interrupt half. The classifier still took
the v1.x branch and still gave its grounds as "error half is bit 16 alone", which is what
§9.3's predicate actually tests. The discriminator has now been exercised against two
different register words, not one.
---

## 10. Milestone 4b (SDHC-4b) — the card becomes a BLOCK BACKEND

### 10.1 The gap this closes

After §8 and §9 the driver could do everything to the card and the operating system could
do nothing with it. Boot AC identified the bench card
(`:: sdhc: card v1.x SDSC byte-addressed blocks=60800 size=29 MiB rca=0x5bbc ::`, MBR
partition type `0x06` start 63 count 60732, ADMA2 cross-checked byte-for-byte against PIO at
three windows) and Boot AD wrote a sector to it and restored it
(`w1 armed=1 … verify=IDENTICAL restore=IDENTICAL -> PASS`). So `read_block_512`,
`read_blocks_512` and — behind `sdw` — `write_block_512` were all proven on metal.

None of it was reachable. `drivers/block.rs` has exactly two backends: the xHCI USB-MSC path,
and `BACKEND_SD` → `drivers::emmc2`. **Every SD arm in that file is
`#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]`** — the Pi's controller — so on
x86 `block::read_block` / `block::write_block` have always meant the USB stick and nothing
else. The card was a driver with no consumer.

SDHC-4b makes it a block backend, so `fs::fat` can mount it.

### 10.2 Selection policy — a THIRD registry handle, not a wider selector

The card is published as `BlockHandle::Sdhc` (`block::SDHC_BLOCK_DEVICE`, reached through
`block::read_block_sdhc` / `read_blocks_sdhc`), alongside the existing `Global`
(`BLOCK_DEVICE`) and `Usb` (`USB_BLOCK_DEVICE`) handles. It is **not** a new value of the
aarch64 `BACKEND` selector, and that is the whole selection policy. Three independent reasons,
any one of which is sufficient:

1. **A selector would steal the boot volume.** This machine boots from a USB card reader, so
   the stick *is* `BLOCK_DEVICE`, and `block::info()` is what the flight recorder,
   `fat::probe_once`, the shell, `fs/unafs.rs` and the installer all read. Flipping a selector
   would silently re-point every one of them at a different disk — PI-FS-2 (a 14 MiB reader's
   `num_blocks` clobbering the SD's global on the Pi), in reverse.
2. **The publish order makes it a race, not a choice.** `sdhc::probe` runs inside the x86 PCI
   probe; the stick enumerates later, and on x86 `publish_usb_geometry` claims the global
   **unconditionally**. A card registered into the global would simply be overwritten a moment
   later — and the "selector" would decide nothing while looking like it decided something.
3. **Refusal beats precedence.** With a separate handle there is no precedence rule to get
   wrong. A caller that wants the internal card must NAME it, and nothing in the tree names it
   except this arc's read-only mount witness. Every existing caller is untouched *by
   construction* rather than by a policy that has to keep being right.

**Proof of non-interference, at the source level.** There is no new statement anywhere in
`read_block`, `write_block`, `read_blocks`, `write_blocks` or `publish_usb_geometry` — not one
`#[cfg]`, not one branch. The change is additive entry points plus one extra arm in the
handle/source matches, and with the knob off the enum variant does not exist, so those matches
are byte-identical to the pre-4b tree.

**Proof of non-interference, on the wire.** §10.5.

### 10.3 SINGLE FAT WRITER — what this arc does and does not do about it

`flight_recorder.rs`'s module doc documents, with A/B evidence, the hazard a second mountable
volume walks straight into. `fs/fat.rs`'s `with_fat_lock` / `with_dir_lock` are **deliberately
INERT on x86** (masking IRQs across the `hlt`-driven xHCI BOT pump would hang the core), so on
this target the tree's rule is *at most one FAT/directory MUTATOR*. When the recorder was a
second one, the measured result was cross-linked chains (`GROW.BIN` chain length 5/6 where 2
was expected) and delete-witness first-free snapshots stolen mid-verdict: recorder stubbed out
→ 0/3 FAIL, recorder on → 3/3 FAIL. The recorder's fix was to stop being a mutator at all —
reserve `UNAOS.LOG` once, then only ever write in place.

**What SDHC-4b does:** it adds a READER.

* The SDHC volume is mounted as a **separate, by-value `FatFs`** (`BlockSource::Sdhc`) that
  shares no state with the boot volume's mount. The one cross-volume global in `fs/fat.rs` is
  `ALLOC_HINT`, which is documented advisory-only and is read by the cluster ALLOCATOR — a
  path a read-only mount never enters.
* `fat::write_sector` and `fat::write_sectors` **refuse a `Sdhc` source unconditionally, in
  every cfg**, through one function (`refuse_sdhc_write`) that names the reason once per boot
  and returns `FatError::Unsupported` — a refusal, not a device fault. This is the same
  blanket refusal PIUSB-27 shipped for `Usb`, which USB-WRITE later lifted in its own arc with
  its own witness ladder.
* Therefore no FAT entry, no directory sector and no data cluster of the internal card is
  written by this build, and the count of x86 FAT mutators is unchanged at **one**.

**What it does not do:** it does not make the volume writable, and it does not claim the
hazard is solved. Two things could make a FAT-layer write to this volume safe, and neither is
in this arc:

1. `with_fat_lock` / `with_dir_lock` become REAL on x86. They cannot simply be un-inerted —
   the reason they are inert is the BOT pump, so this needs a different mechanism (a
   non-masking mutex the storage service task can respect), not a flag flip.
2. The SDHC writer adopts the recorder's shape — reserve once at a point provably before any
   other writer exists, then only write in place, which is not a FAT mutation after bootstrap.

**The block-layer write pair is a different question, answered differently.**
`block::write_block_sdhc` / `write_blocks_sdhc` exist and route to `sdhc::write_block_512`,
but they are additionally `sdw`-gated (so a default image still contains **no CMD24 command
word at all**, preserving §8's property), and the only route to them is
`PartitionRange::write_block(s)` with an explicitly `Sdhc`-handled range. `fs/fat.rs` never
calls `PartitionRange::write_block` — its writers go straight to `write_sector` /
`write_sectors` — so no FAT mutation can arrive there. Without `sdw` the same entry point
exists and REFUSES with a one-shot witness, fail-closed in the same direction as USBFALL F1.
The installer's two `BlockHandle` matches also gained explicit `Sdhc` refusal arms: nothing
constructs an `Sdhc` install target, and a medium-destroying write is the last place to leave
an arm falling through.

### 10.4 The knob, the witnesses, and how each says NO

`sdhcblk` is a cargo feature wired in `unaos/arroyo` (mapping + the aarch64 strip + the
`x86-all` `KERNEL_CFG_MATRIX` leg) and in `unaos/builder/src/main.rs` — a knob wired into
arroyo alone ships the backend disabled while the `⚡ kernel features:` banner claims it is on
(the s42/INSTGUI and WXN-M3b lesson).

> **BOOT-STORAGE (GR26): the polarity is now DEFAULT-ON.** It was `UNAOS_SDHCBLK=1`, opt-in,
> from GR20 until GR26. It is now on unless `UNAOS_NOSDHCBLK=1` is set. `UNAOS_SDHCBLK=1` is
> still accepted and still means "on", so existing playbooks keep working. See §12 for the boot
> that forced the change. Everything below about what OFF means still describes
> `UNAOS_NOSDHCBLK=1` exactly: the enum variants do not exist, no registry slot or entry point
> is compiled, and the registration call site in `sdhc::bring_up` is unlinked.

Registration is the LAST thing `bring_up` does, after `verify_read`, `verify_multiblock`,
`adma2_smoke`, `verify_adma_ab` and `write_selftest`. That ordering is the point: registration
is the statement *a filesystem may trust this device*, and it should only be made about a card
whose read path this boot has already exercised and reported on.

Three distinguishable silences, which is what makes the witness falsifiable:

| observation | means |
|---|---|
| no `:: SDHCBLK:` line at all | `register_sdhc` published nothing. **Read `:: SDHCREG: … ::`, not the silence** — see the correction below. |
| `registered …` then `no FAT volume … (NotFat)` | the card is readable but carries no BPB this reader accepts. The `:: PART: mbr-raw handle=sdhc …` census printed just above is the medium's own bytes. |
| `registered …` then `no FAT volume … (Io)` | the registry has the card but a read of LBA 0 failed — which CONTRADICTS the bring-up read witnesses, and is a finding about the driver, not the medium. |
| `registered …` with `blocks=0` | impossible: `register_sdhc` refuses a zero-block card and says so instead of publishing a device every later bound check would reject. |

### 10.5 QEMU evidence (2026-08-07)

QEMU attaches `sdhci-pci` + `sd-card` by default (§4), so the whole path is exercisable
without the bench. `target/sdcard.img` was rebuilt as a **16 MiB image mirroring the metal
card's layout verbatim** — classic MBR, primary slot 1, type `0x06`, start LBA 63 — with a
FAT16 filesystem, one file and one subdirectory on it.

Armed (`UNAOS_SDHCBLK=1 ./arroyo test-fat part 45`), the card mounts end to end:

```
:: SDHCBLK: registered internal SD card as block handle Sdhc — blocks=32768 (16 MiB)
   addressing=byte (global BLOCK_DEVICE untouched) ::
:: PART: mbr-raw handle=sdhc dev_blocks=32768 sig=55aa ::
:: PART: mbr handle=sdhc slot=1 type=0x06 boot=0x00 start=63 count=32705 end=32768 ACCEPT ::
:: PART: mbr census handle=sdhc protective=0 accepted=1 rejected=0 ::
:: SDHCBLK: FAT mounted READ-ONLY on the internal SD card (16 MiB): FAT16 vol@LBA63
   volsec=32704 bps=512 spc=4 nfat=2 fatsz=32sec reserved=4 fat@LBA67 data@LBA163
   clusters=8151 rootdir@LBA131 (32sec) ::
:: SDHCBLK: sdhc root directory (2 entries) ::
:: SDHCBLK:             82       HELLO.TXT ::
:: SDHCBLK:   <DIR>              SUBDIR ::
```

Three controls, all run at 40–45 s:

* **blank card, knob armed** → `mbr census handle=sdhc sig=absent — not an MBR` followed by
  `:: SDHCBLK: no FAT volume on the internal SD card (16 MiB, NotFat) ::`. The instrument says
  NO on a medium that deserves a NO.
* **no controller, knob armed** (`UNAOS_NOSDHCI=1`) → zero `SDHCBLK` lines, and the boot
  volume mounts normally. Registration cannot fire without a card.
* **knob OFF** → zero `SDHCBLK` lines.

**What knob-off costs the image, measured rather than asserted.** One worktree, one
`target/` dir, this tree vs `3d4ba446`, no knobs on either side: the x86 kernel ELF's `.text`
(682 479 bytes) and `.rodata` (91 336 bytes) are **byte-identical**. `.data.rel.ro` differs in
exactly 32 bytes, and every one of them is the `line` field of a `core::panic::Location` whose
`file` is the 27-character path `crates/kernel/src/fs/fat.rs`, shifted by 68 — the number of
lines of doc comment and `#[cfg]`-gated code this arc inserted ABOVE those panic sites. There
is no other difference. (A naive whole-file hash DOES differ, which is why the comparison is
per-section; and it differs for that reason alone.)

**Non-interference, measured.** Between the knob-off and knob-armed runs the boot volume is
identical — same census (`handle=global protective=0 accepted=1 rejected=0`), same mount
(`FAT32 vol@LBA2048 volsec=194560 bps=512 spc=1 nfat=2 fatsz=1497sec reserved=32 fat@LBA2080
data@LBA5074 clusters=191534 rootclus=2`), same 15-entry root — and the **named verdict sets
are identical: 37 PASS / 0 FAIL on both runs**. That set includes exactly the fixtures the
flight-recorder A/B failure destroyed: U10 (`write_grow`), U10c (`create_in_root`), U10d
(`delete_located`), U11m2 (deferred delete) and U6gx all PASS with the knob armed, and the
recorder still reports `:: FR: UNAOS.LOG reserved … — flushes are write-in-place only (single
FAT writer preserved) ::`. The only run-to-run differences in the two logs are `[wc-d]`
compositor frame counters and the recorder's reserved cluster number, which moves because the
armed kernel binary is a different size and the ESP files land differently.

### 10.6 The falsifiable metal prediction

On the next attended metal boot with `UNAOS_SDHCBLK=1`, after the `[sdhc] … CARD IDENTIFIED`
and `w1 … -> DRYRUN` lines already established by Boots AC/AD, the log must contain:

```
:: SDHCBLK: registered internal SD card as block handle Sdhc — blocks=60800 (29 MiB)
   addressing=byte (global BLOCK_DEVICE untouched) ::
:: PART: mbr handle=sdhc slot=1 type=0x06 boot=0x?? start=63 count=60732 end=60795 ACCEPT ::
:: PART: mbr census handle=sdhc protective=0 accepted=1 rejected=0 ::
:: SDHCBLK: FAT mounted READ-ONLY on the internal SD card (29 MiB): FAT16 vol@LBA63 …
```

`blocks=60800`, `start=63`, `count=60732` and `end=60795` are Boot AC's numbers, not estimates
— a different value in any of them falsifies either this arc's geometry publication or the
Boot AC reading, and the raw `mbr-raw` line printed above the verdict says which. The mount
line is the real prediction and it can fail honestly: if partition 1 turns out not to hold a
BPB this reader accepts, the line reads `no FAT volume … (NotFat)` and the arc has still
delivered a working block backend with a truthful witness. What must NOT appear under any
outcome is a `:: SDHCBLK: FAT write REFUSED …` line — nothing in this build writes through the
FAT layer to that card, so that line firing would mean a caller exists that this analysis
missed.

The boot volume's own lines (`FS: FAT mounted: FAT32 …`, the `FR: UNAOS.LOG reserved …`
witness) must be unchanged from the previous boot. Any change there is the regression this
section's selection policy exists to prevent.

### 10.7 ✅ METAL-CONFIRMED — Boot AG, bench rMBP, 2026-08-07 (first flight)

Tip `30354af6` (SDHC-4b rides at `1d47b97a`), capture `rmbp-gr16-s73`, slice
`~/unaos-bench/scratch/gr20/bootAG-slice.log`, pace record
[`bootpace.md §10q`](../01_BOOT_HAL/bootpace.md). Gates: mbench **33/33 required, 0
forbidden**; `serial-analyzer --wxn` **exit 0**. Read the capture with `awk`, not `grep`.
Boot AH (`8d76eb71`) reproduced the whole of it the same day.

**The internal card is a mountable filesystem.** §10.6's prediction was published before the
flight and came back to the number — `blocks=60800`, `start=63`, `count=60732`, `end=60795`,
all of them Boot AC's readings and none of them estimates:

```
[   2528ms] :: SDHCBLK: registered internal SD card as block handle Sdhc — blocks=60800 (29 MiB) addressing=byte (global BLOCK_DEVICE untouched) ::
[   2549ms] :: PART: mbr handle=sdhc slot=1 type=0x06 boot=0x00 start=63 count=60732 end=60795 ACCEPT ::
[   2549ms] :: PART: mbr census handle=sdhc protective=0 accepted=1 rejected=0 ::
[   2551ms] :: SDHCBLK: FAT mounted READ-ONLY on the internal SD card (29 MiB): FAT16 vol@LBA63 volsec=60732 bps=512 spc=4 nfat=2 fatsz=60sec reserved=1 fat@LBA64 data@LBA216 clusters=15144 rootdir@LBA184 (32sec) ::
[   2552ms] :: SDHCBLK: sdhc root directory (10 entries) ::
```

The mount was §10.6's real prediction and it was allowed to fail honestly as
`no FAT volume … (NotFat)`. It did not. **Ten root entries were listed by name and size** —
`HELLO.BIN 72`, `STAT.ELF 8472`, `VUG.ELF 12568`, `PULSE.ELF 12568`, `hello.txt 109`,
`readme.txt 59`, `SCRATCH.BIN 1024`, `GROW.BIN 512`, `S8W.BIN 64`, `BLOCK.TXT 197` — which is
a filesystem read, not a sector dump.

**Both must-not-appear conditions held, and they are the half that could have convicted the
arc.** Zero `:: SDHCBLK: FAT write REFUSED …` lines anywhere in the slice — a single one would
have meant a caller writing through the FAT layer to this card that §10.3's analysis missed.
And the boot volume's own witnesses are unchanged:

```
[  13118ms] FS: FAT mounted: FAT32 vol@LBA2048 volsec=124733440 bps=512 spc=64 nfat=2 fatsz=15223sec reserved=32 fat@LBA2080 data@LBA32526 clusters=1948483 rootclus=2
[  13124ms] :: FR: UNAOS.LOG reserved 262656 bytes @cluster 3 reused=true stamped=true — flushes are write-in-place only (single FAT writer preserved) ::
```

**The SINGLE FAT WRITER invariant of §10.3 is intact and says so on its own line.** The two
volumes are visibly distinct in the log rather than inferred to be: the `global` handle prints
its own independent MBR census (`PART: mbr handle=global … type=0x0b … start=2048
count=124733440 … ACCEPT`) alongside the `sdhc` one.

**Cost — outside the measured window, not zero.** The GPACE span closes at 2528 ms and the
registration, MBR parse, mount and listing all run between 2528 and 2552 ms, so **no pace lane
contains this work**: `gui` is unchanged at 2542 ms from the previous boot and `sdhc=325ms` is
identical. The wall-clock cost appears only as the first `BPACE` line moving 2548 → 2552 ms.
About 4 ms, and "it cost nothing" would be the wrong reading of an unmoved total.

**What this does and does not close.** §10.3's scope is unchanged — this handle is **read-only
by construction** and the arc adds no write path to it, so nothing here bears on 4c. The
identification path (§9) and the armed write self-test (§8) both ran on this boot unchanged
and passed, so the block backend does not disturb the layers underneath it.

---

## 11. Milestone 4c (SDHC-4c) — the FIRST PERSISTENT WRITE, bounded to a reserved extent

SDHC-4b mounted the internal card and refused every FAT-layer write to it unconditionally. 4c
replaces that single refusal with a single **permit**, at the same seam, and the card becomes
writable — but only inside one published interval of LBAs, fixed before the first write is
possible.

This is the arc that makes anything in UnaOS survive a reboot. It is deliberately the smallest
possible version of that: one file, one extent, one sector written and read back.

### 11.1 The shape: adopt-only, reserve-once

§10.3 named two paths out of 4b. 4c takes path (b) in its strongest variant — **host-staged
reserve, zero kernel FAT mutation on the card, ever**:

1. The **host** stages a fixed-size (64 KiB), contiguous `UNALOG.BIN` in the root of the card's
   FAT volume.
2. The kernel **adopts** it: locate the entry, require `size >= 64 KiB` and a valid chain head,
   require that this system made the file (it starts with `:: SDHC4C-REC:`, or it is exactly 64 KiB
   of one fill byte, 0x00 or 0xAA; anything else is a person's and is never written, SR10275),
   walk the chain it already has, require exactly **one contiguous run**, derive the absolute LBA
   extent, prove it, publish it.
3. Every later write is admitted only inside that extent.

The kernel never calls `create_in_root`, `write_grow`, `delete_located` or `alloc_cluster` with
`source == Sdhc`, in any cfg. The flight recorder still needs those (cases B and C of
`reserve_log`) because it must work on a volume it did not prepare; the card is media the host
prepares, so 4c keeps **only** the recorder's case A — the zero-mutation case that already fires
on every real boot. There is no bootstrap window to reason about, because there is no bootstrap.

Consequence: the x86 FAT-mutator count stays at **one**, on the *boot* volume, unchanged. The card
acquires a writer that is not a mutator, so there is nothing to serialize it against and no lock is
introduced or claimed. §10.3's `ALLOC_HINT` non-interference argument survives verbatim — a path
that never allocates never enters `alloc_cluster`.

### 11.2 The writable sector set, and why it is closed

Implementation: `crates/kernel/src/fs/sdhc4c.rs` (the permit) and the reserve/verify pass in
`fs/fat.rs` (`FatFs::sdhc4c_reserve`, `FatFs::sdhc4c_write_verify`), driven from `sdhc_probe_once`.

A build can write to the internal card **only** through `fs::fat::write_sector` /
`write_sectors` with `source == Sdhc`, and both call `sdhc4c::permit_write` before the block layer
is reached. It admits `[lba, lba+count)` iff:

1. the permit state is `ST_ARMED`, and
2. `EXTENT_LBA <= lba` and `lba + count <= EXTENT_END`.

`EXTENT_LBA`/`EXTENT_END` are stored **exactly once**, by `arm`, under a compare-exchange on the
state (`ST_UNATTEMPTED -> ST_ARMING`). Nothing else in the kernel stores to them; `permit_write`
only loads. Both initialise to 0, so even a torn read yields an empty interval, which admits
nothing — the initial values fail closed on their own.

Before arming, the reserve pass proves four independent bounds:

| # | check | what it closes |
|---|---|---|
| 1 | `lba >= data_start` | **the load-bearing one.** On FAT the boot sector, the reserved sectors, both FAT copies and the FAT16 fixed root all live BELOW `data_start`. This single inequality puts every one of them permanently out of reach, whatever the chain walk returned. |
| 2 | `end <= data_start + count_of_clusters * spc` | the extent cannot run past the addressable data region |
| 3 | `in_extent(lba, n)` | the volume's `tot_sec` AND the partition table's declared length — two separate on-disk claims, the same check every read of the volume passes |
| 4 | `end <= sdhc_info().num_blocks` | the device's own capacity, asked of the block layer rather than derived from the BPB |

No knob widens the set. `permit_write` carries no `cfg` beyond the module gate, takes no bypass
argument, and is the only producer of `Ok(())` on the path. `sdw` gates whether a CMD24 ladder
exists in the image at all (§8's property, preserved — the default x86 image still contains no
CMD24 command word); it cannot loosen the bound, only remove the ability to write anything.

### 11.3 The bounds self-test

Immediately after arming, `selftest_bounds` attempts four spans that must be refused — one sector
below the extent, one above, one straddling the top edge, and one whose length overflows — through
`in_reserved_extent`, **the same function `permit_write` calls**. It cannot pass against a copy of
the arithmetic that has drifted from the real one. If any span is admitted, the permit disarms
itself on the spot and the card reverts to read-only.

It deliberately does not go through `permit_write`, so a passing self-test leaves `refusals=0` and
the must-not-appear refusal line absent: a self-test must not forge the arc's own failure
signature.

### 11.4 FRGUARD composition

FRGUARD (`drivers/block.rs`) answers a different question about a different handle: may the
*Default* slot be written, given the boot volume's `BS_VolID`. It refuses in exactly one state,
`BM_SUBSTITUTED`. That is the Boot AI-2 configuration, in which 4c's target IS the boot medium —
and it is the case the extent bound exists for. A write to the medium the kernel booted from is
admitted only inside the reserved file's own clusters, checked in absolute LBAs at the point the
CMD24 is about to be issued: one level BELOW where FRGUARD checks, and per sector rather than per
handle. FRGUARD is neither consulted nor weakened; it keeps refusing `Default` writes in that state
exactly as before. The reserve witness prints the boot serial and the card's volume serial side by
side so the two verdicts can be read together.

### 11.5 The witnesses

```
:: SDHC4C: reserve NAME=UNALOG.BIN cluster=K size=S runs=1 lba=[A..B) sectors=N permit=ARMED (…) ::
:: SDHC4C: selftest bounds extent=[A..B) — 4/4 out-of-extent spans REFUSED (…) ::
:: SDHC4C: in-place write ok bytes=W lba=[A..B) readback=MATCH fnv=0x……… ::
:: SDHC4C: tally fat-mutations-on-sdhc=0 permits=N refusals=0 cmd24=N armed=1 ::
```

Every failure instead produces `permit=UNARMED (<reason>) — the card stays READ-ONLY`, which is a
**successful** outcome of the arc: it degrades to exactly 4b. The reasons are distinguishable —
no FAT volume, absent, a directory, too short, no valid chain head, malformed chain, short chain,
fragmented, and one per failed bound.

`fat-mutations-on-sdhc` is a **real** counter, not one that can only print 0. It is incremented in
`with_fat_lock_src` / `with_dir_lock_src` — the two wrappers every FAT-table RMW (`set_fat_entry`,
`alloc_cluster`) and all six directory RMW bodies funnel through — whenever the source is `Sdhc`.
Any future code that mutates the card's FAT or directory is caught by construction, whether or not
the write beneath it is then refused.

The must-not-appear line is `:: SDHC4C: permit REFUSED …`.

### 11.6 QEMU coverage — the ladder actually executes

§4's card image used to be a blank 16 MiB file, which meant an adopt-only arc could only ever be
compiled and skipped under QEMU. `builder/src/main.rs::stage_sdhc4c_volume` now lays down a FAT16
superfloppy carrying the same reservation, written in plain Rust (no `mkfs.vfat`/`mtools`
dependency) so the geometry is fixed exactly and the builder can print the extent it staged. The
kernel's witness must name the same interval — a cross-check computed independently on the other
side of the boot, not a tautology.

`UNAOS_SDCARD_BLANK=1` restores the blank image, which is the fixture for the refusal path.

Measured on this tree, all four polarities `EXIT=0`:

| run | fixture | outcome |
|---|---|---|
| A | staged card + `sdw` | `lba=[97..225)` matching the builder's prediction, selftest 4/4, write ok, `readback=MATCH`, `cmd24=1`; a re-boot on the same image preserves the volume and writes a NEW record (different `fnv`) |
| B | staged card, no `sdw` | ARMED, `in-place write SKIPPED … no CMD24 ladder`, `cmd24=0` |
| C | blank card | `no FAT volume` → `permit=UNARMED`, card stays read-only |
| D | no `sdhcblk` | not compiled; zero `SDHC4C` lines |

Host-side byte check of `target/sdcard.img` after run A — the check no in-kernel counter can fake:
boot sector intact; the two FAT copies byte-identical; chain 2..33 contiguous with EOC at 33 and
cluster 34 still FREE; root directory entry unchanged and no new entry; sector 97 carries the
record; sectors 98..224 still 0xAA; every sector at or after 225 still zero. **Exactly one sector
of a 16 MiB medium changed, and it is the first sector of the reserved extent.**

QEMU-green is not correct — the metal predictions are published in
`~/unaos-bench/scratch/gr22/sdhc4c-predictions.md`, keyed on Boot AG's geometry
(`lba(c) = 216 + (c-2)*4`, so a 64 KiB file at cluster 2 predicts `lba=[216..344)`).

### 11.7 What 4c does NOT do

* It does not lift `sdw` to default-on. §10.3's open question Q1 stands, and this arc takes the
  recommended answer: a default image still contains no CMD24 ladder.
* It does not add CMD25. `write_blocks_sdhc` still loops single-block CMD24, and `cmd24=` is now
  the instrument that prices it — the number the one-volume collapse needs.
* It does not touch the installer's `Sdhc` refusal arms, the `publish_usb_geometry` guard, or the
  shell → `irqstorage` routing. Those remain the collapse prerequisites listed in §10.

### §11.5 Review corrections — what the closure claim does and does not say

An adversarial review reproduced the host-side proof with an independent BPB decoder sharing no
code with the kernel or the builder, and confirmed the property that matters: **a permitted write
cannot reach the boot sector, the reserved sectors, either FAT copy, the FAT16 root directory, or
any sector outside the reserved file's own clusters.** It also falsified three claims as worded.
They are corrected here rather than quietly edited, because each is the kind of statement a later
arc would otherwise inherit as proven.

1. **The set is closed at the FAT LAYER, not on the medium.** SDHC-4a's `write_selftest`
   (`drivers/sdhc.rs:3165`, called unconditionally from `bring_up`) writes and restores
   `num_blocks - 1` on every `sdw` boot, outside this permit, under its own seven-rung ladder —
   LBA 60799 on the bench card, visible in Boots AL/AM/AN/AO as
   `:: sdhc: w1 armed=1 lba=60799 ... verify=IDENTICAL restore=IDENTICAL -> PASS ::`. SDHC-4c
   inherits that write; it does not create it, and it must not claim the medium sees only its own.
2. **`lba >= data_start` is tautological** — `valid_cluster(c) => c >= 2` and
   `cluster_lba(c) = data_start + (c-2)*spc`, so the check can never fire, and it is not
   independent of the BPB (`data_start` is on both sides). The BPB-independent bounds are
   `in_extent` (the MBR partition claim) and `num_blocks` (from the block layer).
3. **"Exactly one sector changed" means one sector DIFFERS.** Three were written: the record at the
   extent's first sector, plus `num_blocks - 1` twice by the 4a ladder (pattern, then restore),
   which the byte comparison cannot see because it comes back identical. Also note the staged
   QEMU superfloppy now places 4a's scratch sector INSIDE the mounted volume's extent — slack
   beyond the last cluster (data ends at LBA 32764, scratch is 32767), where the previous blank
   image put it outside any filesystem.

### §11.6 Prerequisites before the extent is written more than once per boot

- **Bind the extent to device identity.** The published extent is absolute LBAs with no `vol_id` /
  `num_blocks` binding, and nothing re-checks at write time. Harmless while arm and write happen
  inside one `sdhc_probe_once` call with one write per boot — but the moment a service loop writes
  repeatedly, a hot-swap makes the extent point at a different medium. Close it the way
  `flight_recorder.rs`'s FRSTAMP does before that arc lands.
- **~~cfg blind spot~~ — CLOSED, and re-measured in GR26.** The claim was: `sdhcblk` and `sdw` are
  carried by exactly one NAMED leg (`x86-all`) and it carries BOTH, so `all(sdhcblk, not(sdw))` —
  the write-refusal arm and this module's skip arm — is type-checked by zero legs. That is true of
  `KERNEL_CFG_MATRIX` and FALSE of `./arroyo check`, which also runs the derived GATE-CFG-MIX legs.
  Measured on the BOOT-STORAGE tip by dumping `build_cfg_legs`: **`x86-mix-2` carries `sdhcblk`
  without `sdw`** (and `x86-mix-3/4/6` carry neither, `x86-mix-0/5/7` carry both). No
  `x86-sdhcblk-nosdw` leg is needed. This matters more after BOOT-STORAGE than before it, because
  `all(sdhcblk, not(sdw))` is now the DEFAULT SHIPPING x86 polarity rather than a knob combination.
  Note the mix legs are INDEX-DERIVED from `[features]` order, so this is a measurement of one tree,
  not a standing guarantee — re-dump it if a feature is added or renamed.
- **The bench card carries no reserved file.** Boot AO's root listing has 11 entries and no
  `UNALOG.BIN`, so the first metal boot of this build takes the honest-refusal path
  (`permit=UNARMED (absent from the card's root directory)`) and writes nothing. Staging the file
  is a prerequisite for exercising the interesting path — and clusters 2+ are already occupied, so
  the staged file will NOT start at cluster 2 and the extent will not be `[216..344)`. Read the
  first cluster K off the host before the boot; the extent is `[216 + (K-2)*4 .. +128)`.

---

## 12. BOOT-STORAGE (GR26) — the opt-in default made the boot volume unreachable

### 12.1 The observation: a fully verified card that no filesystem could see

GR26 Boot D, bench rMBP, capture `~/unaos-bench/capture/gr26-bootD/ttyUSB0.log` (read with
`awk`, not `grep`). The machine now boots from a SINGLE SD card in its INTERNAL slot — one
FAT32 volume carrying both the `esp` and `data` trees at its root. The operator ran
`bg /fat/VUG.ELF` and it failed: no VUG.

The SDHCI driver had done everything right. In 21 ms it took the card from CMD0 to a verified
geometry and then spent 60 ms proving it could read it:

```
[  14712ms] [sdhc] bdf 3:0.1 CARD IDENTIFIED — 124735488 blocks, block-addressed, csd v2
[  14715ms] [sdhc] verify mbr p0 type=0x0b start=2048 count=124733440 end=124735488 fits-capacity=1
[  14750ms] [sdhc-ab] verdict windows=3 match=3/3 — adma2 agrees with the pio control byte-for-byte
```

A 60 GiB SDXC card, block-addressed, CSD v2, an MBR whose single FAT32-LBA partition fits the
CSD capacity, and three ADMA-vs-PIO windows — LBA 0, mid-card, and the last eight blocks —
matching byte-for-byte. Then, from every consumer in the boot, for the next seven minutes:

```
[  14775ms] :: wifi: firmware staging deferred — no program-source block device yet …
[  32333ms] :: WINX-2: no FAT volume on any program-source handle (handles=global=absent sdhc=unbuilt) …
[  46113ms] [wc-x] desktop-app DECLINE reason=no-storage … waited=30000ms handles=global=absent sdhc=unbuilt
[  46113ms] :: [midden] exec-probe "VUG.ELF" -> NO VOLUME (NoDisk; handles=global=absent sdhc=unbuilt)
```

### 12.2 The conviction

One word, printed by `SourceCensus`: **`sdhc=unbuilt`**.

`drivers/block.rs` §APPLOAD renders that field in three deliberately distinguishable ways —
`sdhc=present` (a card registered), `sdhc=absent` (the feature is in the image, nothing
registered), `sdhc=unbuilt` (**no `sdhcblk` in this image**, so the handle does not exist to be
consulted). Only the `#[cfg(not(all(target_arch = "x86_64", feature = "sdhcblk")))]` arm of
`source_census` can produce `unbuilt`. The image carried no `sdhcblk`, therefore the

```rust
#[cfg(feature = "sdhcblk")]
{ … crate::drivers::block::register_sdhc(num_blocks, block_addressed); }
```

call site at the tail of `sdhc::bring_up` was not compiled, therefore `SDHC_BLOCK_DEVICE` did
not exist, therefore `program_source()` had nothing to return and every consumer above declined
correctly. `storage_slot=0` on the xHCI side is the other half and is not a defect: there is no
USB stick on this machine any more, so the global handle is legitimately empty.

The chain stopped at the BUILD, not at the driver. Nothing in the driver, the block layer, the
partition decode or the FAT reader was wrong.

### 12.3 The fix: the polarity, because the premise expired

GR20 chose opt-in on an argument stated verbatim in `arroyo`: *"this machine BOOTS from a USB
card reader, so the stick is `BLOCK_DEVICE`"*. Under that premise the internal card was a
SECOND, optional source and opt-in was right.

That premise is gone. The bench rMBP boots from the internal slot, which makes that reader the
ONLY program source on the machine — and with the knob off there is no handle for it, so the
DEFAULT x86 image is one that cannot reach its own boot volume. So `sdhcblk` is now default-on
(`UNAOS_NOSDHCBLK=1` opts out), inverted in **both** places the "kept in sync" law names:
`unaos/arroyo` and `unaos/builder/src/main.rs`.

What default-on costs is bounded and was already argued for in §10:

* **Nothing claims the global slot.** `register_sdhc` publishes a THIRD handle and says so in
  its own witness (`global BLOCK_DEVICE untouched`).
* **`program_source` puts the global FIRST.** On any boot where a stick enumerates, the answer
  is bit-identical to `info()` and the `Sdhc` arm is never reached — which is what makes the flip a
  strict superset of every boot that already worked.

  > **Review finding, recorded not fixed — that precedence is the wrong way round under the NEW
  > premise, and this arc is what makes it reachable by default.** On the machine the flip exists
  > for, the boot volume is the internal card and the global slot is empty. `publish_usb_geometry`
  > claims the global UNCONDITIONALLY on x86, so any USB stick an operator inserts merely to READ
  > becomes the program source mid-boot, and `/fat` silently stops meaning the volume the machine
  > booted from — `bg /fat/VUG.ELF` would resolve against the stick. Before this arc there was no
  > `Sdhc` handle to displace, so the state did not exist. FRGUARD already refuses the WRITE half of
  > exactly this scenario (`BM_SUBSTITUTED`; Boot AI-2, `docs/SECURITY.md`), which means the kernel
  > HOLDS the evidence needed — `BootInfo::boot_volume_serial` — and `program_source` does not
  > consult it. The fix is its own arc, not a review edit: prefer the handle carrying the boot
  > volume serial, fall back to the current global-then-`Sdhc` order when the serial is 0 or found
  > on neither handle (the same fail-open direction FRGUARD takes). Until then, the operating rule
  > for this machine is: do not insert a USB stick while programs are expected to load from `/fat`.
  >
  > **CLOSED by the `psrc-precedence` arc — see §13.** The precedence now consults FRGUARD's boot-
  > medium verdict, the `:: PSRC: … ::` witness says which handle won and why, and the b43 staging
  > path searches the non-preferred handle for any role the program source did not carry. The
  > operating rule above is retired; the fail-open case it protected against is now named on the
  > wire (`reason=serial-unproven verdict=unproven`) instead of being an unwritten bench habit.
* **The card stays read-only because a default image has no `sdw`** — not because the FAT layer
  refuses. *(Review correction. An earlier wording of this bullet said "the FAT layer refuses every
  write to a `Sdhc` source, unconditionally". That was GR20's property and §11 — SDHC-4c — replaced
  it: `write_sector`/`write_sectors` admit a span that lies inside the reserved extent
  (`fs::sdhc4c::permit_write`).* The gate that is actually load-bearing here is `sdw`, which this arc
  does NOT flip and which stays opt-in: without it the image contains no CMD24 ladder, so
  `block::write_block_sdhc` is the refusing stub (`no `sdw` feature … no CMD24 ladder`) and
  `FatFs::sdhc4c_write_verify` is the SKIP stub. **What the flip does widen is the meaning of
  `UNAOS_SDW=1`:** it now implies `sdhcblk` too, so an `sdw` build reaches the SDHC-4c reserve pass
  on the internal card without the second knob GR20 required. That is a knob an operator sets
  deliberately to write the card, so it is a widening to record, not a hazard to fix here.
* **FRGUARD fails OPEN.** `default_writable()` refuses in exactly one state — `BM_SUBSTITUTED`,
  where the boot volume serial was POSITIVELY located on the other handle. `BM_UNKNOWN` and
  `BM_UNPROVEN` both allow writes. On the QEMU harness the verdict is `BM_UNPROVEN` and the
  recorder is untouched, which the suite now prints on every run.

### 12.4 The witness: `:: SDHCREG: … ::`

The GR20 witness table (§10.4) had a bullet that Boot D falsified outright:

> *no line at all → `register_sdhc` never ran, i.e. no card was identified*

Boot D identified a 60 GiB card, verified it three ways, parsed its MBR — and printed no line,
because the call site was compiled out. The inference from silence was wrong, and the only
evidence anywhere in 421 seconds of capture was one word inside a census emitted by a DIFFERENT
subsystem thirty seconds later, whose reading required knowing that `unbuilt` and `absent` are
different sentences.

So the seam that decides it now says so at the seam. `sdhc::bring_up` prints, from **both** cfg
arms, on its unconditional tail:

```
:: SDHCREG: handle=built register=ok blocks=N addressing=block — the internal card IS a program source this boot ::
:: SDHCREG: handle=built register=REFUSED blocks=0 … — the internal card is NOT a program source this boot ::
:: SDHCREG: handle=UNBUILT (no `sdhcblk` in this image) blocks=N — the card was identified and read-verified, but NO block handle exists to publish it under … ::
```

**It cannot be vacuous.** It sits on the tail of `bring_up`, so it prints on every boot that
identifies a card at all; its three renderings are distinguishable; and each is reachable —
`register_sdhc` returns `false` on a zero-block card, and `UNAOS_NOSDHCBLK=1` still builds the
third. `fs/fat.rs`'s falsified doc bullet has been corrected to point here.

**It is also the discriminator for the next boot.** With the knob default-on, a boot that still
cannot reach `/fat` reads `handle=built register=ok` here and the question has moved downstream
to `:: SDHCBLK: no FAT volume … ::`, which already separates `NotFat` (the card carries no BPB
this reader accepts — with the `:: PART: mbr-raw handle=sdhc …` census above it as the raw
bytes) from `Io` (a read of LBA 0 failed, contradicting the bring-up witnesses). Three layers,
three sentences, no re-flight needed to learn which one said no.

### 12.5 Gates

`./arroyo check` green both arches; `UNAOS_WC=1 ./arroyo check` green (12 cfg legs — both
`sdhcblk` polarities still type-check, since only `x86-all` carries the feature). `./arroyo
test` green, and it now exercises the path end to end by default:

```
:: SDHCREG: handle=built register=ok blocks=32768 addressing=byte — the internal card IS a program source this boot ::
:: SDHCBLK: registered internal SD card as block handle Sdhc — blocks=32768 (16 MiB) addressing=byte (global BLOCK_DEVICE untouched) ::
:: SDHCBLK: FAT mounted READ-ONLY on the internal SD card (16 MiB): FAT16 vol@LBA0 …
:: FRGUARD: boot volume serial 0xfabe1afd found on NEITHER handle … writes ALLOWED (guard DISARMED) ::
```

`./arroyo test-fat sf 300` green including the three legs whose metal twins failed on Boot D —
`WINX-2` (STAT.ELF), `WINX-8` (VUG.ELF) and `PULSE-W` (PULSE.ELF) all `-> PASS`, plus `U11m2`.

**Coverage limit, named:** the QEMU `Sdhc` fixture is a FAT16 SUPERFLOPPY at LBA 0; the metal
card is MBR-partitioned FAT32 (p0 type=0x0b @ 2048). The combination *MBR × `Sdhc` source* is
therefore fixture-uncovered. It is covered compositionally — `mount_source`'s partition/BPB
ladder is source-agnostic and is exercised on MBR by `test-fat part`, while the `Sdhc` read
dispatch is exercised by the superfloppy above — but the composition itself is proven only on
metal. (`test-fat part` cannot run inside the agent sandbox: `make-fat-img.sh` needs `sfdisk`,
which is present on the host and absent from the sandbox. Pre-existing, unrelated to this arc.)

### 12.6 The falsifiable metal prediction — GR26 Boot B

Same card, same slot, media built from this tip with no storage knob set at all. The log must
contain, in this order:

```
[sdhc] bdf 3:0.1 CARD IDENTIFIED — 124735488 blocks, block-addressed, csd v2
:: SDHCREG: handle=built register=ok blocks=124735488 addressing=block — the internal card IS a program source this boot ::
:: SDHCBLK: registered internal SD card as block handle Sdhc — blocks=124735488 (60906 MiB) addressing=block (global BLOCK_DEVICE untouched) ::
:: PART: mbr handle=sdhc slot=1 type=0x0b … start=2048 count=124733440 end=124735488 ACCEPT ::
:: SDHCBLK: FAT mounted READ-ONLY on the internal SD card (60906 MiB): FAT32 vol@LBA2048 …
:: SDHCBLK: sdhc root directory (N entries) ::   ← must list VUG.ELF, STAT.ELF, PULSE.ELF
```

`124735488`, `2048`, `124733440` and `124735488` are Boot D's own readings, not estimates — a
different value in any of them falsifies either this arc or the Boot D parse, and the
`mbr-raw` census printed above the verdict says which.

And the census must FLIP at every consumer that declined on Boot D: `handles=global=absent
sdhc=present`. `global=absent` is expected and correct (no USB stick on this machine); it is
`sdhc=unbuilt` → `sdhc=present` that is this arc's whole claim. `bg /fat/VUG.ELF` must load.

**Also expected, and NOT a defect** *(review correction — the first version of this section omitted
them, and an analyst reading it would have met unpredicted lines)*: default-on compiles SDHC-4c, so
the reserve pass runs on this boot. Boot AO's root listing has 11 entries and no `UNALOG.BIN`
(§11.6), so the honest-refusal path is what should print — a `:: SDHC4C-ROOT: …` census, a
`permit=UNARMED … absent from the root directory …` disarm, and the closing tally. Nothing is
written. If the host HAS staged `UNALOG.BIN` since, the pass arms and then prints `:: SDHC4C:
in-place write SKIPPED … this build carries no `sdw` feature …` with `cmd24=0`, which is still
nothing written.

What must NOT appear under any outcome *(review correction: the first version of this list named
`:: SDHCBLK: FAT write REFUSED …`, a string that exists nowhere in the tree — an unfalsifiable
tripwire. These are the strings the code can actually emit)*: `:: SDHCBLK: WRITE refused — this
build carries no `sdw` feature …` or `:: SDHC4C: permit REFUSED at …` (either means something tried
to write the card through a caller this analysis missed — the SKIP stub above returns before the
block layer, so neither can fire on the reserve pass), a `:: SDHC4C: in-place write` verdict other
than `SKIPPED`, or a `:: FRGUARD: SUBSTITUTION …` line while the recorder is expected to work.

If the mount still fails, `SDHCREG` reads `handle=built register=ok` and the finding is
downstream — `NotFat` indicts the medium's BPB, `Io` indicts the driver. Either way Boot B does
not need a Boot C to say which.

---

## 13. PSRC (GR26) — the program source follows the BOOT VOLUME, not the handle order

§12.3 recorded a review finding rather than fixing it: *"that precedence is the wrong way round
under the NEW premise, and this arc is what makes it reachable by default."* This section is that
fix. Nothing in §12 is retracted; the `sdhcblk` flip stands, `register_sdhc` still leaves the global
slot untouched, and `SDHCREG` still says so at the seam. What changes is one question's answer.

### 13.1 The defect, restated in one sentence

`publish_usb_geometry` claims the global `BLOCK_DEVICE` **unconditionally** on x86, and
`program_source` preferred the global **unconditionally** — so on the bench rMBP, whose boot volume
is the card in the internal slot, a USB stick inserted merely to CARRY files became the program
source mid-boot. `/fat` would stop meaning the volume the machine booted from, and
`bg /fat/VUG.ELF` would resolve against the stick.

This is not hypothetical. It is the b43 workflow: `CLEAN_ROOM_POLICY.md` §4 says UnaOS ships no
firmware, so the three blobs arrive on a stick the operator plugs in — which, under the old rule,
silently retargeted every program load on the machine.

### 13.2 The evidence was already in the kernel

FRGUARD (GR21) refuses the WRITE half of exactly this substitution. It holds
`BootInfo::boot_volume_serial` — `BS_VolID` read by the UEFI loader off LBA 0 of its own
loaded-image device — and derives, once per global-slot claim, a verdict about where that volume
actually is:

| verdict | meaning |
| --- | --- |
| `BM_MATCH` | the global slot CARRIES the boot serial |
| `BM_SUBSTITUTED` | the boot serial is on the `Sdhc` handle, not the global — a proven substitution |
| `BM_UNPROVEN` | on neither handle: the boot medium is unreachable through the block layer |
| `BM_UNKNOWN` | not yet derived for the current occupant |

`program_source` simply did not consult it. Now it does.

### 13.3 The rule

1. **`reason=boot-serial`.** If the boot serial is non-zero AND the verdict positively locates the
   boot volume on a handle AND that handle is still populated, that handle wins.
   `BM_MATCH` → `Global`, `BM_SUBSTITUTED` → `Sdhc`.
2. **`reason=fallback-order` / `reason=serial-unproven`.** Everything else keeps the historical
   global-then-`Sdhc` ladder. That is: serial 0 (`verdict=disarmed`), serial on neither handle
   (`verdict=unproven`), verdict not yet derived (`verdict=undecided`), and a verdict naming a
   handle the registry no longer holds (`verdict=stale-handle`).

Fail-open in the same direction FRGUARD takes, for the same reason: an unidentified or unreachable
boot volume is a reason to SAY SO, not a reason to guess.

**Every boot that already worked is unchanged.** A USB-booted machine derives `BM_MATCH` and arm 1
returns the global — bit-identical to `info()`, the same slot, the same read path. The only boot
whose answer moves is the one where the boot volume was positively found somewhere else.

### 13.4 Cost, and why there is no new cache

`program_source` runs per open — twenty-five shell FAT verbs, every exec probe, the desktop-app
storage gate on each main-loop pass while it waits, the wifi staging poll. It must not read a
sector and must not be callable into a masked deadlock.

It does neither, because **the cache it needs already exists**. `BOOT_MEDIUM_VERDICT` is derived
once, from an unmasked main-loop context (`flight_recorder::service`), precisely because deriving
costs sector reads (`fat::volume_serials` walks LBA 0, the GPT spans and every MBR partition start);
and `publish_usb_geometry` resets it to `BM_UNKNOWN` whenever a new device claims the global slot,
precisely so a hot-plug cannot inherit the previous occupant's verdict. A SECOND cache here would
duplicate that invalidation and manufacture the stale-handle hazard it was meant to avoid.

The whole decision is two atomic loads on top of the two `Option` reads the function already did.

**The one residual staleness is handled structurally, not by invalidation.**
`unpublish_usb_geometry` deliberately does NOT reset the verdict — resetting it would turn a
`BM_SUBSTITUTED` refusal into a fail-open and WEAKEN FRGUARD. So arm 1 wins only if the handle the
verdict names is still `Some`; a verdict naming an empty slot falls through to arm 2 and prints
`verdict=stale-handle`.

**Is the verdict derived in time?** In exactly the case that needs it. `flight_recorder::service`
returns early while `info()` is `None`, so a card-ONLY boot never derives at all — and that costs
nothing, because with the global slot empty the fallback ladder already lands on `Sdhc`. The
verdict only matters when BOTH handles are populated, which is precisely the state in which the
recorder's gate passes and the derivation runs.

**The residual window, stated (review, GR26).** The x86 ordering is fixed and favourable:
`register_sdhc` runs synchronously inside `pci::init` (`sdhc::probe` → `bring_up`), while
`publish_usb_geometry` runs from the main loop's deferred SCSI bring-up (`xhci::service_storage`,
held until the enumeration queue drains). The card is therefore always registered first, and every
poll-until-present consumer — `wifi::service`, `desktop_uefi::desktop_app_service`,
`shell::fatverb_storage_witness` — resolved and parked on `Sdhc` at the first main-loop pass, long
before a stick can arrive. What is NOT closed by construction is the INTRA-PASS window on the one
pass where a stick claims the global: `service_storage` resets the verdict near the top of that
pass and `flight_recorder::service` re-derives it at the bottom, so in between arm 2 runs with
`verdict=undecided` and the ladder answers `Global`. A **per-call** consumer that resolves inside
that window — a shell verb or an exec dispatched on exactly that pass — gets the stick for that one
call. Bounded to a single pass, requires a hot-plug concurrent with the call, read-side only
(FRGUARD still refuses the write), and visible in the capture as the transient
`psrc=global … verdict=undecided` line. Closing it would cost either a sector read on the hot path
or a second cache, both of which §13.4 rejects for stronger reasons.

### 13.5 The witness: `:: PSRC: … ::`

The census vocabulary of §12.2 is extended, not replaced — the line ends with the same
`SourceCensus` rendering (`global=present sdhc=present`) every declining consumer already prints,
so the decision and the handles it was made over read as one sentence.

```
:: PSRC: psrc=<global|sdhc|none> reason=<boot-serial|fallback-order|serial-unproven> verdict=<match|substituted|unproven|undecided|disarmed|stale-handle|unbuilt> boot_serial=0xXXXXXXXX handles=global=… sdhc=… ::
```

**Change-only, not once-only.** A per-call line would flood (per open); a once-only line would hide
the exact event this arc exists for — the moment a stick claims the global and the preference has
to refuse it. The latch stores the packed decision, so the wire carries one line per DISTINCT
answer: a boot whose answer never changes prints once, a boot where a stick arrives prints the flip.

**It cannot be vacuous.** It is emitted from `program_source` itself, which every program-loading
consumer in the tree calls, and from BOTH cfg arms — an image without `sdhcblk` prints
`reason=fallback-order verdict=unbuilt`, so "this build cannot substitute" is a sentence on the
wire rather than an inference from silence (the exact inference §12.4 records as falsified).
Strings-reachability on a built `esp-x86` kernel confirms all seven `verdict=` tokens and all three
`reason=` tokens are in `.rodata`. **Read that gate for what it is (review, GR26):** presence in
`.rodata` proves the arm was compiled, not that it can fire, and rustc interns overlapping literals
(`unproven` shares storage with `serial-unproven`, `unbuilt` with ` sdhc=unbuilt`), so the token
count is not a per-arm proof either. Per-arm reachability is the argument above, not the strings
gate: in a default (`sdhcblk`) image `verdict=unbuilt` is compiled but **unreachable** — its only
caller is the `#[cfg(not(sdhcblk))]` arm — and it is reachable only in an image built without the
knob. The other six are each reachable in an `sdhcblk` image.

*Note for the aarch64 lane:* the non-`sdhcblk` arm compiles on every target, so a Pi boot gains one
`:: PSRC: psrc=global reason=fallback-order verdict=unbuilt … ::` line per distinct answer. Log
only — the returned handle on that arm is byte-for-byte the pre-PSRC `info()` answer.

### 13.6 The b43 staging path — the honest answer is "search the other handle too"

With the preference in place, a machine booted from the card no longer mounts a stick as its
program source. The firmware blobs live on that stick. So `wifi::firmware::stage_attempt` (the
WIFI-REARM retry-aware entry that replaced `stage_once` on trunk; the two-volume search reconciles
INTO it — see `firmware.rs`) — the one caller that would otherwise regress — now runs **two
passes**:

1. the program source (`block::program_source()`), then
2. if the set is still incomplete, the OTHER populated handle
   (`block::alternate_program_source()`), for the missing roles only.

**Why widening is safe here and nowhere else:**

* **Read-only.** This module writes no sector, so the substitution FRGUARD refuses — this system's
  data landing on a medium it did not boot from — cannot arise.
* **Additive, per role.** The second pass skips any role already staged, so the preferred volume
  wins any file present on both. A second volume can ADD a missing image; it can never replace one.
* **Same shape as the search already there.** The loader already walks three directories per volume
  and three names per directory, for the same reason: firmware is a "wherever I can find it" read.
* **Never silent.** Each `STAGED` line names its volume (`on source=… label=… fp=…`), and the
  second pass announces itself (`searching the other populated handle (source=…) … READ-ONLY, and
  a role already staged is never replaced`).

The alternative — documenting "the blobs go on the card" — would mean "to try a firmware blob,
re-flash your boot volume on another machine". That is a worse OS, and `CLEAN_ROOM_POLICY.md` §4's
premise is that the user supplies the files at runtime, on whatever media they have.

**Flagged for the integrator:** `wifi/firmware.rs` now carries a local `source_of_handle`, a copy of
`fs::fat`'s private `source_of`. `fs/fat.rs` is outside this arc's lane, so publishing that mapping
belongs to the FAT layer's own arc. The compiler enforces the load-bearing half: both matches are
total over `BlockHandle`, so a fourth handle is a build error in both places, never a mis-route.

### 13.7 The falsifiable metal predictions

Both assume the §12.6 media and the bench rMBP (boot volume = the 60 GiB card, internal slot).

**Boot B — card only, no stick.** The global slot is empty, so `flight_recorder::service` returns
early and the verdict is never derived. Exactly ONE `PSRC` line for the whole boot, and it must be
one of these two — the `:: FRGUARD: boot volume serial …` line printed at publish time says which:

```
:: PSRC: psrc=sdhc reason=serial-unproven verdict=undecided boot_serial=0x???????? handles=global=absent sdhc=present ::   (serial ARMED)
:: PSRC: psrc=sdhc reason=fallback-order verdict=disarmed  boot_serial=0x00000000 handles=global=absent sdhc=present ::   (serial ABSENT)
```

`psrc=sdhc` is the load-bearing token either way, and `bg /fat/VUG.ELF` must load. No
`:: FRGUARD: SUBSTITUTION …` and no `:: FRGUARD: Default slot … CARRIES …` line can appear: the
derivation gate never opens.

**Card + stick.** The card registers at PCI probe, long before xHCI enumerates, so the FIRST line is
Boot B's. When the stick claims the global, `publish_usb_geometry` resets the verdict,
`flight_recorder::service`'s gate opens, and `evaluate_boot_medium_once` runs. On the bench layout
(MBR p1 FAT32 @ LBA 2048; the UEFI loader reads `BS_VolID` off the ESP partition's own LBA 0, and
`volume_serials` walks every MBR partition start) the boot serial IS findable on the `Sdhc` handle,
so the expected sequence is:

```
:: PSRC: psrc=sdhc reason=serial-unproven verdict=undecided boot_serial=0x???????? handles=global=absent sdhc=present ::
:: FRGUARD: SUBSTITUTION — the boot volume serial 0x???????? is on the INTERNAL Sdhc card (blocks=124735488), not in the Default slot (blocks=N, … none of them ours); Default writes REFUSED ::
:: PSRC: psrc=sdhc reason=boot-serial verdict=substituted boot_serial=0x???????? handles=global=present sdhc=present ::
```

That third line is the arc's whole claim: the stick is present, it owns the global slot, and `/fat`
still means the card. `bg /fat/VUG.ELF` must load the card's VUG, not the stick's.

**And the honest failure mode, named in advance.** If `evaluate_boot_medium_once` instead prints
`found on NEITHER handle`, the verdict is `BM_UNPROVEN`, the fallback ladder runs, and the second
line reads `psrc=global reason=serial-unproven verdict=unproven` — the stick DOES take over. That is
the specified fail-open, not a bug in this arc, and the `FRGUARD` line above it says exactly why.
The discriminator is whether the loader's `BS_VolID` matches a BPB `volume_serials` can reach; if
Boot B shows `boot_serial=0x00000000`, this case is guaranteed and the finding is in the loader's
`read_boot_volume_serial`, not here.

**With the stick carrying the b43 blobs**, the same boot must additionally show the two-pass search:

```
:: wifi: firmware set incomplete on the program source (0/3) — searching the other populated handle (source=global) for the missing roles; READ-ONLY, and a role already staged is never replaced ::
:: wifi: ucode STAGED /B43/ucode29_mimo.fw bytes=… on source=global label='…' fp=… ::
:: wifi: firmware set COMPLETE 3/3 staged on source=sdhc … + source=global … ::
```

> **RESOLVED — WIFI-REACH (GR26) landed the second-handle wait.** The defect below is the
> card-early / stick-late bench timing this section predicted; it is now closed in
> `wifi/mod.rs` + `wifi/firmware.rs`, exactly as scoped in the deferral note that used to stand here.
> The original analysis is retained for the record.
>
> **The defect (as predicted).** `wifi::service` (`wifi/mod.rs`) is a forward-only state machine: it
> runs `bus::census()` on one main-loop pass, then calls the staging entry on the FIRST pass where
> `block::program_source()` is `Some`. On the bench machine the internal card is registered
> synchronously inside `pci::init` (`register_sdhc`), before the main loop runs at all — so
> `program_source()` is already `Some(Sdhc)` on main-loop pass 1 and the staging entry fires there,
> while the USB stick's `publish_usb_geometry` happens many passes later from the deferred SCSI
> bring-up. Pre-WIFI-REACH, `alternate_program_source()` was therefore `None` at that first attempt,
> the two-volume search's pass 2 found no alternate, and the module printed a terminal INCOMPLETE and
> ran arc 2 an epoch before the stick could be looked at — signature
> `:: wifi: firmware set INCOMPLETE 0/3 … on source=sdhc …` with **no** `searching the other
> populated handle` line anywhere in the capture.
>
> **The fix (WIFI-REACH).** `firmware::stage_attempt` takes a `commit` flag and gains a third
> outcome, `StageOutcome::Pending`: incomplete, with no second handle present to search, printing
> nothing terminal. On that outcome `wifi::service` moves `S_WAIT_STORAGE` → a new `S_WAIT_ALT` state
> and HOLDS arc 2 and the terminal verdict until either the USB storage-ready edge fires
> (`block::take_usb_ready()`, which has no other x86 consumer — its only consumer
> `fat::piusb27_service` is `#[cfg(target_arch = "aarch64")]`, so the two live on disjoint arches and
> cannot race) or a bounded deadline (`ALT_WAIT_MS` = 30 s) expires. On the edge the two-volume
> search re-runs with the stick as the alternate and settles COMPLETE; on the deadline a committing
> attempt (`commit == true`, which never returns `Pending`) forces the honest INCOMPLETE and arc 2
> refuses on the starved count exactly as before. Both invariants hold by construction — exactly one
> terminal verdict (the committing attempt always prints it; `Pending` prints nothing), and arc 2
> runs once on a final count (only from `finish_and_park`, never on a `Pending`/`Retry`). The state
> machine stays strictly forward-only: `S_START` → `S_WAIT_STORAGE` → `S_WAIT_ALT` → `S_PARKED`. The
> upload refusal at `B43_SHM_UCODE` is untouched. `block.rs` needed no change (the edge already
> existed); the whole fix is in `wifi/mod.rs` plus the one new outcome arm in `firmware.rs`. The
> expected capture with the stick carrying the blobs is in `wifi_bcma.md` (WIFI-REACH section).

### 13.8 Gates

`./arroyo check` green both arches; `UNAOS_WC=1 ./arroyo check` green (12 cfg legs). QEMU suites
OFF by operator order (metal day). Strings-reachability verified on a built `esp-x86` kernel for
every new witness arm, and on a `UNAOS_WIFI=1 ./arroyo esp-x86` kernel for the wifi two-pass arms
(the `wifi` feature is opt-in, so a default `esp-x86` carries none of that module).

Byte-identity where this file claims it: the diff touches only `program_source` and the new PSRC
section. `read_block`, `write_block`, `read_blocks`, `write_blocks` and `publish_usb_geometry` are
untouched — not one new statement, not one new `#[cfg]` — so §SDHC-4b's standing claim holds
verbatim. FRGUARD's predicate, its verdict states and its refusal are unchanged; PSRC only READS
the verdict FRGUARD already publishes.

### 13.9 Reconciliation with WIFI-REARM (GR26, `psrc-reconcile`)

The `wifi-rearm` arc landed on trunk BEFORE this arc merged, refactoring the same
`wifi/firmware.rs` staging path into a retry-aware `stage_attempt() -> StageOutcome`
(`Settled | Retry`) with a storage-wait heartbeat. The two wifi refactors conflicted; the
`psrc-reconcile` arc merged both so neither regresses. The block-layer precedence
(`program_source`/`alternate_program_source`/`psrc_witness`) and this section applied to trunk
unchanged (the file was byte-identical to this arc's base). In `firmware.rs` the two-volume search
(`stage_pass` over the program source, then the alternate handle) now runs INSIDE the retry-aware
entry: a deferred mount on EITHER volume returns `Retry`, and the no-double-stage guarantee moved
from "the `Retry` arms sit above the `FW_SET` loop" to "`stage_pass` skips any role already in
`STAGED`", which holds across both volumes and across re-attempts. §13.7's bench-timing defect is
narrowed (both passes fire whenever both handles are present at attempt time) but not closed, and
its note now carries the verified fix mechanism.

Reconcile gates, all green on trunk `13d18bad`: `./arroyo check`, `UNAOS_WC=1 ./arroyo check`,
`UNAOS_WIFI=1 ./arroyo check`, and `UNAOS_WIFI=1 UNAOS_WIFI2=1 ./arroyo check`. Strings-reachability
on a `UNAOS_WIFI=1 ./arroyo esp-x86` kernel confirms both the retry witnesses (`re-attempting`, the
`still deferred … the poll is LIVE` heartbeat) and the two-volume witness (`searching the other
populated handle`). Wifi-feature knob-off byte-identity: the default (wifi-off) `esp-x86`
`kernel.elf` is bit-identical with the `firmware.rs`/`mod.rs` edits applied and reverted
(`sha256 14ae8e95…`, snapshot + `git apply -R`, never `git stash`).

---

## 14. SDHC-4b (driver half) — CMD25 WRITE_MULTIPLE_BLOCK on PIO

Milestone 4a gave this driver its first card write: `write_block_512`, a polled single-block CMD24,
behind the `sdw` feature (`UNAOS_SDW=1`), with four gates and a seven-rung boot self-test
(§8). Its own header closed with *"Multi-block CMD25, block-layer registration and any filesystem
write are 4b/4c and are not here."* §10 and §11 have since built the second and third of those in
`drivers/block.rs` and `fs/sdhc4c.rs`. **This section is the first of the three: the driver's own
multi-block write.**

Emitter: `unaos/crates/kernel/src/drivers/sdhc.rs`, §"Step 9" and §"Step 9b", both **appended at the
file's end** and both entirely `#[cfg(feature = "sdw")]`. Nothing above them moved.

### 14.1 What it is, and what it deliberately is not

It is exactly two things:

* **`write_blocks_512(lba, count, buf) -> Result<busy_ms, BlockError>`** — one polled CMD25
  WRITE_MULTIPLE_BLOCK closed by the controller's Auto CMD12 STOP_TRANSMISSION, mirroring the shape
  of the existing CMD18 read path (`read_blocks_pio_on`) rather than inventing a second one.
* **`write_multiblock_selftest`** — a boot fixture that proves it against the read path, on a window
  it has re-proved blank per block, with stash and verified restore.

It is **not** a change to any existing caller. `drivers::block::write_blocks_sdhc` still LOOPS
`write_block_512`, sector by sector, and that is deliberate rather than unfinished:
`fs::sdhc4c` accounts the FAT layer's card traffic as `cmd24=N` and publishes `cmd24 == bytes / 512`
as a falsifiable prediction of that arc (§11.2, `fs/sdhc4c.rs:207-208`). Re-pointing that path at
CMD25 would make a published witness name a command the card never saw. Renaming the counter is
`fs/sdhc4c.rs`'s change to make, in the arc that makes it; this file does not make a witness lie in
order to be faster. §14.6 states the wiring that is therefore still owed.

### 14.2 The command sequence, and what each citation buys

Sources: the **SD Host Controller Simplified Specification 3.00** for the register side and the **SD
Physical Layer Simplified Specification** for the card side — the same two this file has cited since
milestone 1.

| step | spec | what it fixes |
| :-- | :-- | :-- |
| CMD25 WRITE_MULTIPLE_BLOCK, R1, data present | Physical Layer §4.3.3 ("Data Write") | the card accepts blocks continuously until stopped, and signals busy on DAT0 whenever its write buffer is full |
| Transfer Mode: Multi/Single Block Select = 1, Block Count Enable = 1, **`TM_DIR_READ` omitted** | Host Controller §2.2.5 | there is no positive "write" bit — the ABSENCE of the direction bit is what makes the transfer a write, which is why `write_block_512` calls it out and so does this |
| CMD12 STOP_TRANSMISSION, R1b, issued as **Auto CMD12** | Host Controller §2.2.5 (Auto CMD12 Enable) | Block Count Enable is therefore not optional: the block counter is the only thing that tells the controller when the transfer ended and the STOP is due |
| Auto CMD12 failure → error-half bit 8 (`INT_ERR_AUTO_CMD`), reason in Auto CMD Error Status | Host Controller §2.2.18 | a failed STOP leaves the CARD streaming; the raw word is printed, not decoded, because a later reader needs it to attribute the failure |
| programming-busy wait on DAT0 (Command Inhibit (DAT), Present State bit 1) | Physical Layer §4.6.2.2 | the blocks are off the FIFO but not yet in flash |
| CMD13 SEND_STATUS afterwards | Physical Layer §4.10.1 | programming-phase failures are reported by NO controller interrupt, and `prg` carries no error bit — a clean R1 whose CURRENT_STATE is not `tran` is a write that is not durable |

**The timeout correction is the part that is engineering rather than transcription.** §4.6.2.2 states
the WRITE timeout as a **per-block** figure of 250 ms. `PROG_BUSY_TIMEOUT_MS` (500 ms) is already
that figure doubled for margin — 4a's constant, unchanged. `DATA_TIMEOUT_MS` (200 ms) is a **READ**
bound, the 100 ms read-access ceiling doubled, and it is **below the spec's own write figure**. The
CMD18 read path waits on `DATA_TIMEOUT_MS` per block and is right to. A CMD25 path that copied that
shape would convict a perfectly legal card of a timeout mid-stream the first time it went busy on a
full write buffer — a first CMD25 failing for a reason that is not CMD25, which is the diagnosis
failure this whole file is organised against. So every wait in the write path that card programming
can hold off — Buffer Write Ready between blocks, Transfer Complete at the end, and the closing
DAT0 busy — uses `mb_write_budget_ms(count) = PROG_BUSY_TIMEOUT_MS * count`, saturating.

### 14.3 Still PIO, and reason 4 has changed sides

§"Step 8" gave four arguments for PIO over the ADMA2 engine that is already sitting there: (1) the
DMA law at the top of the file protects HOST memory and says nothing in the write direction —
reverse the direction and a straggling descriptor lands on the MEDIUM, which is the thing being
protected; (2) an armed engine cannot be recalled, a PIO write can; (3) layering — CMD18 was proved
on PIO before ADMA2 went under it; (4) nothing to win, a single-block write is programming-bound.

**Reason 4 is the one CMD25 weakens.** A 64-block transfer is 8192 uncached word writes, which is
real bus time. Reasons 1–3 are untouched and they are the ones that decide it. Proving CMD25 on PIO
first is exactly the argument §"Milestones" 3a already made and won for CMD18, in the direction that
can damage the medium.

### 14.4 Every gate of 4a is kept, and gate 5/7 are re-made PER BLOCK

Gates 1–3 belong to the primitive and are enforced on every call, the same as 4a:

1. **the build gate** — `#[cfg(feature = "sdw")]`. Without the knob no CMD25 word, and no CMD12
   word, is assembled anywhere in the image. 4a's stated property, extended to two more commands.
2. **the physical switch** — Present State bit 19 (inverted sense: 1 = write ENABLED), **re-read at
   the moment of this write**, never trusted from bring-up.
3. **the card's own CSD** — `PERM_WRITE_PROTECT` / `TMP_WRITE_PROTECT`, decoded at identification.

Gate 4 — the blank-sector proof — is not a property of a primitive; it belongs to the caller, and
the fixture makes it **per block**:

| rung | refusal `reason=` | why |
| :-- | :-- | :-- |
| — | `card-too-small` | the window needs `SDW_MB_BLOCKS + 2` blocks: the window, 4a's own scratch sector, and LBA 0 never in reach |
| 5 | `inside-partition-N` | **tested for every block of the window, not for the window as a whole.** A window is only as safe as its least safe sector, and "the top sector is outside every partition" says nothing about the one below it |
| 6 | `window-unreadable` | nothing to stash, so nothing to restore from — and it is the first CMD18 the window has seen, so an unreadable window is refused before anything can be written over it |
| 7 | `nonblank` | **also per block.** The only content a power cut can strand on the card is this driver's own labelled pattern where zeros were |

The window is the `SDW_MB_BLOCKS = 4` blocks **below** 4a's scratch sector (`num_blocks - 1`), never
overlapping it: sharing the sector would mean the second fixture's evidence could be the first
fixture's leftovers. Rungs 1–4 (wp-switch, csd-perm-wp, csd-tmp-wp, gpt) are not repeated because
the fixture runs only after 4a's ladder passed all four seconds earlier — which is the ordering
§14.5 exists for.

**Four, not 64.** It is the smallest count that makes the transfer genuinely multi-block — more than
one Buffer Write Ready re-arm, a real Auto CMD12, a per-block stride to get wrong — while costing
2 KiB of `.bss` per buffer and a bounded ~2 s worst-case budget. A bigger window proves nothing this
one does not and spends medium and boot time to do it.

### 14.5 The ordering IS the instrument

The fixture runs **only after** 4a's single-block ladder reported `restore=IDENTICAL -> PASS`, as a
LINE-NEUTRAL append on that ladder's last statement. If the window then compares badly there is a
boot's worth of evidence — every read witness (`verify_read`, `verify_multiblock`, `adma2_smoke`,
`verify_adma_ab`), plus a CMD24 write that was written, read back and restored byte-for-byte on this
same card, seconds earlier — that indicts **CMD25** rather than leaving "the card", "the read path"
and "the write path" jointly suspect.

The pattern is stamped **per block** (`sdw_make_pattern` puts the block's own LBA at bytes 32..40),
because the new failure mode CMD25 introduces is precisely a transfer that lands its blocks in the
wrong order or at the wrong stride. A differing block whose bytes 32..40 hold a *different* block's
LBA names that failure directly.

**What it still cannot catch**, unchanged from 4a and named so it is not mistaken for covered: a
SYSTEMATIC wrong-LBA write. Pattern, verify, restore and restore-verify all go through the same
`lba_arg`, so a computation that puts the window at the wrong address has every step agreeing with
every other.

### 14.6 The witnesses

Two lines, printed exactly once per boot on which 4a's ladder reached `-> PASS`:

```text
[sdhc] write n=4 lba=32762 verify=ok busy_ms=0
:: sdhc: w2 armed=1 lba=32762 n=4 verify=ok busy_ms=0 restore=IDENTICAL reason=none -> PASS ::
```

`verify=` is what a reader keys on; `busy_ms=` is only ever read beside it:

| `verify=` | means |
| :-- | :-- |
| `ok` | the window was written by ONE CMD25 and read back by CMD18 byte-identical |
| `MISMATCH` | written and read back, and the compare found a difference — the `[sdhc-w] verify … first-diff block=B off=O` line before it carries the offset |
| `UNREADABLE` | the CMD18 verify read itself failed; the window's content is unknown |
| `WRITE-FAILED` | the CMD25 returned `Err`; its reason is already on the wire |
| `SKIPPED` | a gate refused before any write was attempted; `reason=` names which |

`busy_ms=0` on every path that issued no CMD25 — and also, legitimately, on a QEMU card, which
programs in far under a millisecond. That is why a measurement is never read without its `verify=`
token beside it, and why the milliseconds come from the same calibrated TSC `cycles_ms` uses and
read `0` rather than a fabricated figure when the TSC is uncalibrated.

The line's **absence** means one thing and only one: 4a's ladder did not reach `-> PASS`, and its own
`:: sdhc: w1 … ::` verdict says why.

### 14.6a The go-red, and the thing it taught about the restore

The witness was proved to have power by mutation, not by argument: one byte of block 2 flipped on
its way into the FIFO (`word ^= 1` at `i == 0, blk == 2` in the push loop), `UNAOS_SDHCBLK=1
UNAOS_SDW=1 ./arroyo test 200` — run rc **1**, and the wire named the fault exactly:

```text
:: sdhc: w1 ... verify=IDENTICAL restore=IDENTICAL reason=none -> PASS ::
[sdhc-w] verify lba=32763 blocks=4 first-diff block=2 off=0 wrote=0x55 read=0x54
[sdhc] write n=4 lba=32763 verify=MISMATCH busy_ms=0
:: sdhc: w2 armed=1 lba=32763 n=4 verify=MISMATCH busy_ms=0 restore=REWRITTEN reason=readback-differs -> FAIL ::
```

Note the first line: 4a's single-block ladder still says `-> PASS` above the failure. That is §14.5's
ordering claim, measured rather than asserted — the same card, the same read path, the same boot, and
only the multi-block write is indicted.

**AND THE NEXT BOOT REFUSED, WHICH IS THE GATE WORKING AND IS WORTH STATING.** On the reverted tree
the very next run read `verify=SKIPPED ... reason=nonblank -> REFUSED`, and the card held `01` at
block 2 offset 0 of the window. The reason is structural and is not a QEMU artifact: **the restore
goes through the same primitive as the write**, so a primitive corrupt enough to fail the verify
corrupts the restore too, and `restore=REWRITTEN` is exactly the token that says so — the stash write
returned `Ok` and NOTHING was read back or compared. Gate 7 then refused the window on the following
boot rather than writing over bytes nobody had accounted for. Three consequences, none of them a
defect to fix:

* `restore=REWRITTEN` is load-bearing and must never be printed as `IDENTICAL`. 4a's verdict table
  already draws that distinction (§8); this is the first time it has been *earned* by a real failure.
* A `nonblank` refusal on the boot after a `FAIL` is the EXPECTED reading, not a second fault. The
  window stays refused until something zeroes it — which for a throwaway QEMU card is
  `dd if=/dev/zero of=target/sdcard.img bs=512 seek=<lo> count=<n> conv=notrunc`, and for a real card
  is a deliberate operator act. Neither the driver nor the fixture will do it.
* It is also the reason `sdw_blank` accepts the driver's own marker as writable. A pattern write that
  is interrupted leaves a self-identifying sector the next boot may reuse; a *restore* that wrote
  corrupt bytes leaves one it may not. The two outcomes are different on purpose.

### 14.7 What is still owed

Named here rather than implied, because the brief this section answers asked for three things and
this is one of them:

1. **The block-layer wiring.** `write_blocks_sdhc` should route counted writes through
   `write_blocks_512`. It cannot until `fs::sdhc4c`'s `cmd24=` counter is renamed to something that
   is true of both commands — see §14.1. `fs/sdhc4c.rs` and `fs/fat.rs`.
2. **The writable posture.** A `Sdhc` source reports `sdhc=ro` from one definition,
   `fat::BlockSource::write_veto` (`fs/fat.rs:725`), which returns `Some(…)` for `Sdhc`
   unconditionally. Nothing in `drivers/`, `fs/vfs.rs` or `video/prtscr.rs` can change that answer:
   `FatFs::write_veto`, `FatBackend::read_only`, the `HOMESOIL: posture` census and
   `prtscr::mount_capture_target`'s rung 1 are all forwards to it. Turning the card writable is one
   line in that one place, and the `SdMmc` arm beside it is the exact precedent —
   `if crate::drivers::block::tegra_sd_writes_admitted() { None } else { Some(TEGRA_SD_VETO) }`.
3. **The arming knob.** A `UNAOS_SDW_RW=1` posture knob is a cargo feature, and a cargo feature in
   this tree is a four-place wiring: `crates/kernel/Cargo.toml`, `arroyo`'s knob map,
   `builder/src/main.rs` (a knob mapped in one and missing in the other ships the feature disabled
   while the banner claims it is on — the s42/INSTGUI and WXN-M3b lesson), and `arm_features`.

Items 2 and 3 are the mechanism the flight-11 screenshot refusal needs, and both fall outside the
files this section's arc was scoped to. `rmbp-ledger.md` B140 carries the posture truth table they
would implement, and the decision — default-rw boot volume, or ro with a reserved writable area —
that is Peter's and not this arc's.

> **ALL THREE ARE NOW CLOSED — §15 (SDHCPOST, B155) is what closed them, and it found a FOURTH the
> list above did not name: the posture has TWO readers, not one.** `drivers/block.rs`'s
> `handle_write_veto` stated it a second time, and `fs::bootdisk::sdwrite_posture_selftest` leg 8
> compares the two for every source in `fat::ALL_SOURCES` — so lifting item 2 alone, exactly as
> written above, would have turned that leg red (`sdhc=rw!DISAGREES`) and reddened every QEMU run
> through arroyo's generic `-> FAIL` scan. The one line in one place was a one line in TWO places,
> and §15.3 is why it is now genuinely one.

## 15. SDHCPOST (rmbp-ledger B155) — the card becomes WRITABLE, and only under a knob

§14 put CMD25 in the driver and the card was still `ro`, because the posture that decides whether a
file verb may reach the medium was not in any file that arc could touch. This section is that
posture. It is the half flight 11 asked for when Peter pressed Print Screen and the machine said

```text
:: PRTSCR: REFUSED READ-ONLY (source=sdhc … SDHC-4c)
```

### 15.1 The defect, in one sentence

`fat::BlockSource::write_veto`'s `Sdhc` arm returned `Some(…)` **unconditionally**, and every other
reader in the kernel — `FatFs::write_veto`, `FatBackend::read_only`, the `HOMESOIL: posture` census,
`prtscr::mount_capture_target`'s rung 1 — is a forward to it. So three milestones of write
machinery (4a's CMD24, 4b's CMD25, 4c's permitted extent) sat in the image with no path from a file
verb to any of them. Nothing was broken; nothing was connected.

### 15.2 The three conditions, and why a refusal names which one said no

`sdhc=rw` requires all three. They fail for unrelated causes and send a reader to three different
places, so the refusal carries a token rather than a mood:

| # | condition | refusal token | where a reader goes next |
| :-- | :-- | :-- | :-- |
| 1 | the `sdw-rw` feature is BUILT | `sdw-off` | the knob, in all four places (§15.6) |
| 2 | the write-protect PIN, read AT MOUNT, says enabled | `wp-protected` | the slider on the card |
| 3 | the block layer has a LIVE write path (`sdhc_info()` published) | `no-write-path` | whether the card registered at all |

**Condition 2 is deliberately not the read 4a and 4b do.** `write_block_512` and `write_blocks_512`
re-read Present State bit 19 at the moment of *every* write and go on doing so (§14.4 gate 2). The
posture's read answers a different question — *may this VOLUME be mounted writable* — and it is
answered ONCE, at the mount, because that is what `write_veto` exists to do: say no **in advance**,
before a multi-step file verb (`write`'s delete-then-recreate, `mv`) gets part-way. The two reads
cannot disagree dangerously, because the posture is the looser of the pair and the per-write read
still refuses underneath it. A latch also means a volume's posture cannot change under an open file
verb because somebody brushed the slider mid-capture.

The truth table is printed once, at the mount, **whatever the verdict** — including `ro`. An
operator who armed both knobs and still got a read-only card needs the row that says which condition
refused, not the absence of a line.

### 15.3 THE POSTURE HAD TWO READERS, AND §14.7 SAID ONE

This is the finding that changed the shape of the work, and it was not in the owed list.

`drivers/block.rs`'s `handle_write_veto` — A60's per-HANDLE view — carried its own
`BlockHandle::Sdhc => Some(NATIVE_SDHC_VETO)`, and `fs::bootdisk::sdwrite_posture_selftest` **leg 8**
compares the FAT view against the block view for every source in `fat::ALL_SOURCES`:

```rust
let fat_admits = src.write_veto().is_none();
let blk_admits = crate::drivers::block::handle_write_veto(fat::handle_of(*src)).is_none();
if fat_admits != blk_admits { agree = false; }
```

`sdwrite` rides every x86 image, so that leg compiles and runs on `./arroyo test`. Lifting the FAT
arm alone — the "one line in one place" §14.7 describes — would have printed `sdhc=rw!DISAGREES` and
`FAIL ::`, which arroyo's generic `-> FAIL` scan turns into a red run. The fixture built to catch
exactly this drift would have caught it, which is the fixture working.

**The fix is not to keep two arms in step; it is to have one arm.** The single definition is
`drivers::block::sdhc_write_veto`, in that file's tail §SDHCPOST, and BOTH readers forward to it —
the A60 shape, one layer up. Leg 8 now agrees by construction rather than by two authors' care.

The signature is the one unusual part and it is a byte-identity decision as much as an honesty one:
the function takes the caller's own refusal STRING as a parameter. The two callers print about two
different mounts (`NATIVE_SDHC_VETO` is about the native root; `fat.rs`'s is about a FAT volume) and
a reader chasing a refusal must land on the layer that refused. Passing the string in means the
`sdw-rw`-OFF twin is `#[inline(always)] fn(s) -> Some(s)`, so a knob-off image contains exactly the
two strings and exactly the two `Some(…)` it contained before this arc — and `./arroyo knoboff
sdw-rw` can therefore return 0 instead of a reasoned excuse.

### 15.4 CMD25 through the block layer, decided by a number and not by "faster"

§14.1 left `write_blocks_sdhc` looping CMD24 on purpose, because `fs::sdhc4c` published
`cmd24 == bytes / 512` as a falsifiable prediction and re-pointing the path would have made a
shipped witness name a command the card never saw. That was right. It also rested on a premise —
"one sector per file-verb write is the common case" — which is **false for the workload that asked
for the posture in the first place**:

| | |
| :-- | :-- |
| `video/prtscr.rs` hands per `write_grow` | `SLICE_WRITE` = 32 KiB (`prtscr.rs:329`) |
| `write_grow` step 3 pushes the whole-sector interior through | `write_span` → `fat::write_sectors` |
| `write_sectors` chunks at | `MAX_BLOCKS_PER_OP` = `STORAGE_DATA_BYTES / 512` = **64** |
| the driver's own multi-block bound is | `sdhc::MB_MAX_BLOCKS` = **64** |
| so ONE capture slice is | **exactly one CMD25** |
| and the rMBP's 15.5 MB screenshot is | ~484 slices (`prtscr.rs:331`) |
| where the CMD24 loop issued | ~31,700 single-block writes |

**~64× fewer card transactions for one screenshot**, each saved transaction a command, a response, a
Buffer-Write-Ready re-arm and a DAT0 busy poll.

**The route is gated on `sdw-rw`, not on `sdw`, and that is the honest gate rather than the
convenient one.** `fs::sdhc4c`'s counter is printed, and a counter's NAME must name the command the
card actually saw. On a `ro` build the write path really is the CMD24 loop — the only FAT-layer
writes are 4c's reserved-extent ones, which every capture since 4c has been read against — so that
build keeps `cmd24=` **verbatim**, down to the byte. Only an `sdw-rw` build takes CMD25, and only it
prints `sectors=`, whose prediction `sectors == bytes / 512` is true of both commands and names
neither. Neither polarity's witness lies, no existing capture is re-based, and — measured, not
argued — `./arroyo knoboff sdw` stays byte-identical, which it could not have done had the rename
landed on the shipped line. This is what §14.1 meant by "this file does not make a witness lie in
order to be faster", answered rather than deferred.

### 15.5 What SDHC-4c LOSES, stated as a retirement rather than an exception

Two of 4c's load-bearing claims stop being true while `sdw-rw` is on, and `fs/sdhc4c.rs` now says so
in its own module doc rather than leaving them standing:

* *"There is no knob that widens the set."* There is now exactly one.
* *"The card acquires a writer that is not a FAT mutator."* On a writable volume a file verb **is** a
  FAT mutator — it allocates clusters, links the FAT in every copy and publishes a directory entry.

**Why the bound had to go rather than widen**, because the smaller change is the obvious one and it
cannot work: a capture does not write one extent. It CREATES a file (a directory-sector RMW), GROWS
it (an `alloc_cluster` per 32 KiB, each a FAT write to every copy) and publishes its size LAST
(another directory RMW). Those sectors live BELOW `data_start`, where §11's own proof shows the
extent can never reach. A widened extent would admit the data and refuse the metadata — i.e. refuse
the file. So the permit is no longer the gate; the gate is the mount posture, the block layer's
bounds, and the driver's four per-write gates, which are all still there.

The instrument follows the meaning. `note_fat_mutation`'s `!!` defect line keeps its exact sense for
every `ro` build — which is every shipped build — and an `sdw-rw` boot accounts the same event as
`:: SDHC4C: mutation expected …` against a separate counter. Folding the two would have retired an
instrument in order to avoid renaming it.

**What is honestly lost, and it is not mitigated here.** FAT has no journal. A power cut between the
FAT write and the directory write leaves a cluster chain nothing points at; a cut between two FAT
copies leaves them disagreeing. 4c's reserve-once shape had NO exposure to either, because it never
touched a FAT or a directory sector at all. An `sdw-rw` boot has the exposure of any FAT writer.
That is the trade. It is why the knob is opt-in, and it is the substance of the decision B155 puts
to Peter.

### 15.6 The knob, in four places and one type-check leg

`UNAOS_SDW_RW=1` → feature `sdw-rw`, which **implies `sdw`**: without 4a/4b's ladder the image
carries no CMD24 and no CMD25 word at all, so a "writable" volume would admit a mutation to a path
that cannot write a byte — `rw=yes` over a refusing stub, the exact failure A60's one-posture rule
exists to stop.

| place | what it is |
| :-- | :-- |
| `crates/kernel/Cargo.toml` | `sdw-rw = ["sdw"]` |
| `unaos/arroyo` knob map | `[ -n "${UNAOS_SDW_RW:-}" ] && _feats="${_feats}sdw-rw,sdw,"` |
| `unaos/builder/src/main.rs` | `if std::env::var("UNAOS_SDW_RW").is_ok() { feats.push("sdw-rw"); }` |
| `arm_features` | stripped, like `sdw` — x86-only arms, so aarch64 media stay byte-identical |

The builder mapping is the one that matters most in this arc: mapped in arroyo alone, a boot would
print `sdhc=ro` and refuse the capture **on a run the operator armed**, which reads exactly like a
card that said no. The truth-table line exists for the same reason `armed=` does — so the gate
catches that omission instead of the operator (s42/INSTGUI, WXN-M3b). `KERNEL_CFG_MATRIX`'s
`x86-all` leg names `sdw-rw` literally (the ON polarity); `x86-all-nowitness` does not, which is the
OFF polarity type-checked.

### 15.7 A second knob this arc had to unblock: R54 and the session

`PRTSCR` refuses a capture with **no user session** (`Refusal::NoSession`, R54, Peter 2026-09-13:
*"do not hack screenshots to make it work right before multi-user is in"*), and that check is
**first — ahead of the panel and ahead of the volume** (`prtscr.rs:143-146`): *"A capture that can
never belong to anyone must not spin up the PRTSCR-VOL ladder."* So without a session
`mount_capture_target` is never called at all, the PRTSCR-VOL witness never prints, and **no
posture, writable or not, can produce a landed capture.**

`arroyo`'s `UNAOS_LOGIN` note claimed `builder/src/main.rs` carried no mapping and that the x86
`./arroyo test` lane therefore could not compile `login`. **That note was stale** — the builder maps
both `UNAOS_LOGIN` and `UNAOS_LOGINST` — and it is corrected in place, because a false note in the
knob map is how a lane stays believed-impossible. The capture leg of this arc's gate runs with both.

### 15.8 THE DECISION IS NO LONGER OPEN — R59, and why this section is still written in the other polarity

B140 parked one question for Peter: does the boot volume's DEFAULT posture become `rw`, or stay `ro`
with a reserved writable area? **He answered it on 2026-09-22, while this arc was in flight. R59,
verbatim: "read write."**

R59 in full force: the boot volume mounts READ-WRITE **by default, on every board**; the only
refusals left are the card's WP pin and a **named opt-out** for a cold-witness boot (LAWS §3 —
default-on with a named opt-out, never opt-in); the SDHC-4c permit ladder and `UNAOS_SDW_RW`
**retire**; the posture keeps its single definition and only its default flips.

**Everything above is therefore the mechanism and not the shipped polarity, and that is deliberate.**
The flip is a re-cut, not an edit to this arc, for five reasons worth naming so the next brief does
not rediscover them:

1. **The feature inverts in all five wiring places** — `sdw-rw` (opt-in) becomes an opt-out
   `sdw-ro`: Cargo.toml, arroyo's map, `builder/src/main.rs`, `arm_features`, and the
   `k8-reach.registry` row, plus the banner-cert row and the `KERNEL_CFG_MATRIX` leg.
2. **The byte-identity argument inverts with it.** Today the claim `./arroyo knoboff sdw-rw` proves
   is *"the knob-OFF image equals baseline"*. Under R59 the DEFAULT image **must** differ from
   baseline — that is the point of the ruling — and the claim becomes *"the OPT-OUT image equals
   baseline"*. Every knoboff verdict in §15.9 is re-derived, none carries over.
3. **CMD25 and `sectors=` move into the default image.** §15.4's careful split — `cmd24=` kept
   verbatim for the `ro` build, `sectors=` only under the knob — exists to protect a byte-identity
   claim that R59 retires. Under rw-by-default the default path IS CMD25, so the default wire is
   `sectors=` and the `cmd24=` twin is what moves behind the opt-out.
4. **SDHC-4c's permit ladder RETIRES rather than being bypassed.** §15.5 documents the claims as
   "true with `sdw-rw` off, retired with it on". Under R59 "off" is the exceptional case, so the
   module's argument is rewritten around the opt-out rather than around the knob.
5. **"On every board" reaches files this cut does not hold** — `SdMmc`'s posture is A60's
   `sdwrite` on the Orin and the Pi's card is `emmc2`, three drivers and three postures.

What survives the re-cut, unchanged, is everything this section actually built: the ONE definition
with two forwards, the three conditions and their truth table, the WP pin read at mount, the CMD25
route and the measurement that chose it, the `sdhc4c` expected-mutation vocabulary, and the two
`builder/src/main.rs` login lines that made the capture leg reachable at all. The polarity is a
parameter of that mechanism, not its shape.

## 15.9 SDHCRW (rmbp-ledger B166) — the polarity inverts: READ-WRITE by default, on every board

§15.8 listed five reasons the flip had to be a re-cut rather than an edit. This section is that
re-cut, and it is organised as those five reasons answered in order, because that is the shortest
honest way to say what moved and what did not.

**R59, Peter, verbatim, 2026-09-22: "read write."** — in answer to *"boot-volume default posture
(rw vs reserved area)"*. LAWS §3 turns that into a shape: default-on with a **named opt-out**, never
opt-in, and every disk driver the board has in the default image. `sdw-rw` is gone; `sdw-ro`
(`UNAOS_SDW_RO=1`) is the opt-out, and it is the same name on all three boards.

### 15.9.1 Reason 1 — the feature inverts name and polarity in all five wiring places

| place | before (B155) | after (B166) |
| :-- | :-- | :-- |
| `crates/kernel/Cargo.toml` | `sdw = []` (opt-in) · `sdw-rw = ["sdw"]` | `sdw = []` (**default-on**, x86) · `sdw-ro = []` |
| `unaos/arroyo` knob map | `[ -n "${UNAOS_SDW:-}" ] && … sdw,` · `[ -n "${UNAOS_SDW_RW:-}" ] && … sdw-rw,sdw,` | `_feats="${_feats}sdw,"` (unguarded) · `[ -n "${UNAOS_SDW_RO:-}" ] && … sdw-ro,` |
| `unaos/builder/src/main.rs` | `if …var("UNAOS_SDW").is_ok() { push("sdw") }` · same for `UNAOS_SDW_RW` | `feats.push("sdw");` · `if …var("UNAOS_SDW_RO").is_ok() { push("sdw-ro") }` |
| `arm_features` | `sdw` stripped · `sdw-rw` stripped | `sdw` stripped · **`sdw-ro` NOT stripped** (§15.9.5) |
| `scripts/banner-cert.sh` | `sdw-rw|:: SDHCPOST: posture sdw-rw=1 wp-pin=|sdw|measured` | `sdw-ro|:: SDHCPOST: posture sdw-ro=1 wp-pin=unread|-|measured` |
| `scripts/k8-reach.registry` | `UNAOS_SDW_RW  NA  --evidence: … 0 Pi-live …` | row DELETED — the knob is **armed** in `K8_FEATS` now |
| `KERNEL_CFG_MATRIX` | `x86-all` ended `…,uvc,sdw-rw` | `x86-all` ends `…,uvc` (it type-checks the **shipped rw** polarity); three new legs `x86-sdw-ro`, `arm-tegra-sdw-ro`, `arm-pi-sdw-ro` carry the opt-out |

`UNAOS_SDW=1` is still accepted and now decides nothing (the `UNAOS_SDHCBLK` precedent). The
`UNAOS_SDW` registry row went with `UNAOS_SDW_RW`: neither name is in the knob map any more, and a
registry row for a knob the map does not carry is what `k8-reach.py` calls STALE.

Two gate reds were earned and fixed inside this arc, and both are recorded because they are cheap
lessons about this tree's own machinery:

1. The first cut of `x86-sdw-ro` named `sdwrite` in its feature list, to get leg 8 type-checked
   against the refusing twin. `./arroyo check` came back
   `❌ knob→builder wiring: UNAOS_SDWRITE->sdwrite — mapped in arroyo, named by a literal x86 leg,
   and UNREAD by builder/src/main.rs`. The `arm-*-sdwrite` block warns about exactly this in its
   own "UNIVERSE SIDE EFFECT" paragraph. `sdwrite` came back off the leg.
2. The first cut of the `K8_FEATS` arm explained itself by naming `UNAOS_NOSDWRITE` in a comment.
   `scripts/k8-reach.py:86` reads `armed` as every `UNAOS_[A-Z0-9_]+` token between `kernel8()`'s
   braces, so a **mention is an arm**: `❌ k8-reach CONTRADICTION: UNAOS_NOSDWRITE — armed in
   kernel8() AND registered as unarmed`. The comment no longer spells another knob's name.

### 15.9.2 Reason 2 — the byte-identity claim inverts, so it is NOT the proof

§15.8 predicted this and it is worth stating as a rule rather than a note. `./arroyo knoboff sdw-ro`
compares the **knob-OFF** image to the baseline. With the opt-out OFF the image is the new
read-write default, which differs from baseline **by design** — that difference *is* the ruling. A
knoboff verdict here would either be a red that means nothing or a green that means the arc did not
land. **No knoboff is quoted for this arc, anywhere** (LAWS §5, 2026-09-22), and the arroyo knob
block says so at the knob.

The proof is the **replay**, in both polarities, on the same tree:

```text
DEFAULT  (UNAOS_WC=1 UNAOS_QUARRY=1 UNAOS_FTDIRX=1 UNAOS_QEMU_FULL=1 ./arroyo test 240 → rc=0)
  :: SDHCPOST: posture sdw-ro=0 wp-pin=enabled write-path=live -> sdhc=rw reason=none … ::
  :: SDHCBLK: FAT mounted READ-WRITE on the internal SD card (16 MiB): FAT16 vol@LBA0 … ::
  :: sdhc: w1 armed=1 lba=32767 wp_sw=1 … verify=IDENTICAL restore=IDENTICAL reason=none -> PASS ::
  :: SDHC4C: tally … sectors=1 armed=1 posture=rw permits-by-posture=2 expected-mutations=0 ::

OPT-OUT (… plus UNAOS_SDW_RO=1)
  :: SDHCPOST: posture sdw-ro=1 wp-pin=unread write-path=unread -> sdhc=ro reason=opt-out … ::
  :: SDHCBLK: FAT mounted READ-ONLY on the internal SD card (16 MiB): FAT16 vol@LBA0 … ::
  :: SDHC4C: tally fat-mutations-on-sdhc=0 permits=1 refusals=0 cmd24=1 armed=1 ::
```

The write is witnessed, not inferred: `verify=IDENTICAL restore=IDENTICAL -> PASS` is the driver's
w1 self-test writing a sector to the QEMU card and reading it back, and `armed=1` on a run with no
knob set is R59 in one field.

#### The defect the flip exposed on its FIRST replay, and it is the most useful thing in this section

The very first default replay read:

```text
:: SDHCPOST: posture sdw-ro=0 wp-pin=PROTECTED write-path=ABSENT -> sdhc=ro reason=wp-pin ::
:: SDWRITE-POSTURE: posture=on … sdhc=ro card=absent … :: PASS ::
… 14 lines later ::  SDHCBLK: registered internal SD card as block handle Sdhc … ::
… and later still :: sdhc: w1 armed=1 lba=32767 wp_sw=1 … -> PASS ::
```

B155's doc said the pin is read *"on the FIRST posture question of the boot, which IS the mount …
Nothing asks earlier"*. **Something does, and it is a fixture.**
`fs::bootdisk::sdwrite_posture_selftest` (leg 8) drives `write_veto` over every source in
`fat::ALL_SOURCES` on purpose — that is its whole value — and on x86 it runs before `drivers::sdhc`
registers the card. `card_write_protected()` answers `None` with no mapped controller, the gate
fails closed and reads that as PROTECTED (correct in isolation), and `SDHC_WP_AT_MOUNT` then froze
it for the boot. The same boot's slider says ENABLED (`wp_sw=1`). **Every default image would have
mounted read-only for a reason the hardware never gave**, and B155 could not have seen it because
with `sdw-rw` default OFF that function did not exist in a shipped build.

The fix is an ordering fix and not a loosening: with no live write path the answer is
`no-write-path` — always the honest name for "there is no card here yet" — and `sdhc_rw_gate` now
takes **neither** latch on that path. Nothing is admitted that was not admitted before; the pre-card
question still refuses, it just no longer answers for a mount that has not happened. It gets its own
row and its own one-shot, so a boot whose card never registers still says so exactly once:

```text
:: SDHCPOST: posture sdw-ro=0 wp-pin=unread write-path=ABSENT -> sdhc=ro reason=no-write-path
   (asked BEFORE the card registered — typically `sdwrite_posture_selftest` leg 8 …) ::
```

**The lesson, stated for the next polarity flip in this tree:** a default-OFF feature's code has
never run in a shipped build, so its *interaction with boot ordering* is unmeasured no matter how
carefully the feature itself was reviewed. B155's mechanism was right and its call-graph claim was
wrong, and only flipping the default could tell them apart.

### 15.9.3 Reason 3 — CMD25 and `sectors=` ride the default image

`drivers::block::write_blocks_sdhc`'s CMD25 route is now gated
`all(feature = "sdw", not(feature = "sdw-ro"))`, so a counted file-verb write on a plain
`./arroyo test` IS one CMD25. `fs::sdhc4c`'s tally follows it: `sectors=` on the default wire,
`cmd24=` behind the opt-out, and the capture pair above shows both. `cmd24=` is kept verbatim where
the path really is CMD24 — §15.4's split survives, it has simply changed which side is the default.

### 15.9.4 Reason 4 — SDHC-4c's permit ladder retires, and `PRTSCR: REFUSED READ-ONLY` with it

On flight 11 Peter pressed Print Screen and the machine said:

```text
:: PRTSCR: REFUSED READ-ONLY (source=sdhc serial=0x00000000 label=UNAOS-X86 reason=the internal SD
   reader is mounted READ-ONLY — only the reserved flight-recorder extent admits a write (SDHC-4c),
   and no file verb can name it) — no writable USB volume attached either — capture skipped ::
```

**That ladder needed no code change in `video/prtscr.rs`, and this is worth being precise about
because the brief was prepared for the opposite.** `prtscr.rs:579` prints `reason={}` — the string
comes from `write_veto`, which is `fs/fat.rs`'s `BlockSource::Sdhc` arm forwarding to the one
definition. On a default image that arm returns `None`, the refusal is never reached, and the line
cannot print. The SDHC-4c wording lived in the string this arc replaced, not in the screenshot path.
What `prtscr.rs` does still carry is three STALE PROSE references to SDHC-4c's read-only card
(`:153`, `:1189`, `:1414`) — reported, not touched: that file is SCRSHOT-DESKTOP's and is in flight.

`fs/sdhc4c.rs`'s module doc is rewritten around the opt-out rather than the knob: everything it
claims is true **under `sdw-ro`**, and retired on a default image. The permit's first rung
(`sdhcpost_admits`) is now in every default image and the extent rung is what became exceptional —
untouched, line for line, and still the whole gate whenever the posture is `ro`.

### 15.9.5 Reason 5 — "on every board": three drivers, three verdicts, three different proofs

R59 says *read write*, full stop, so the opt-out has to be **one name on every board**. `sdw-ro` is
therefore the first card-posture feature in this tree that `arm_features` does **not** strip, and
the consequence is stated rather than hidden: **aarch64 media are no longer byte-identical across
this knob.** They remain byte-identical across `sdw`, which is still x86-only code and still
stripped.

| board | driver | write path before R59 | what changed | its board leg, and what that leg proves |
| :-- | :-- | :-- | :-- | :-- |
| rMBP (x86) | `drivers/sdhc.rs` | `sdw`, **opt-in** | `sdw` default-on; posture default `rw`; opt-out `sdw-ro` | QEMU replay, both polarities (§15.9.2), plus `x86-all` (rw) and `x86-sdw-ro` (opt-out) compile legs |
| Pi 4 | `drivers/emmc2.rs` | **behind no feature at all** — `write_block`'s `BACKEND_SD` arm has routed to `emmc2::write_block_512` since U9 | nothing on the write path; the **opt-out was what was missing** (LAWS §3's other half) — `default_writable` gains the `sdw-ro` term, `guard_default_write_backend` gains its own refusal line, and `register_sd` states the posture once | `./arroyo kernel8-test` under QEMU raspi4b: `:: SDHCPOST: posture sdw-ro=0 driver=emmc2 write-path=live -> sd=rw reason=none … ::`, plus the `arm-pi-sdw-ro` compile leg for the refusal side |
| Orin (Tegra) | `arch/aarch64/sdmmc_tegra.rs` via `block::write_block_tegra_sd` | `sdwrite`, **already default-on** (A60) | `tegra_sd_writes_admitted()` becomes `cfg!(sdwrite) && !cfg!(sdw-ro)`, and the veto is applied at `write_block_tegra_sd` too so the posture and the entry point cannot be two policies | **compile only — R39.** No Orin QEMU exists and this seat does not proof another seat's board. `arm-tegra-sdw-ro` type-checks the only configuration in which `sdwrite` is built and the card is refused |

The claim "R59's default-on half was already true on the Pi" is not a shrug: it is why the Pi needed
no write-path work and why the honest deliverable there was the escape hatch and a line on the wire.
orin 19–21's opt-in was the presumption R59 removes; A60 had already removed it on the Orin.

### 15.9.6 Flight 12

**Flight 12's knob line carries NOTHING for this — by design, and that is the deliverable.** Both
`UNAOS_SDW` and `UNAOS_SDW_RW` are retired; the card mounts read-write because the image does, and
the operator types nothing. For a **cold-witness boot** — a flight where the card must not be
mutated at all — the operator adds exactly `UNAOS_SDW_RO=1`, on any of the three boards.

What flight 12 should read where flight 11 read `:: PRTSCR: REFUSED READ-ONLY`:

```text
:: SDHCPOST: posture sdw-ro=0 wp-pin=enabled write-path=live -> sdhc=rw reason=none … ::
:: SDHCBLK: FAT mounted READ-WRITE on the internal SD card (…) ::
```

and then a capture that lands, because `mount_capture_target` is no longer refused by the volume.
**Two conditions outside this arc still gate the screenshot** and are named so a failed flight is
diagnosed and not re-litigated: R54's `Refusal::NoSession` runs *first* (§15.7 — no session, no
capture, whatever the posture), and the WP slider on the physical card is still condition 2. A
flight-12 refusal reading `reason=wp-pin` is the slider, not this arc.

### 15.9.7 The pins, and the gates

`scripts/specs/x86-test.spec` gains three REQUIREs and one FORBID (tail-appended, per that file's
CONTRACT). The three REQUIREs name **both** legal rows verbatim — the R59 default and the named
escape — and nothing else. That shape cost a run to learn and the reason is written at the pins: a
flat `-> sdhc=rw` REQUIRE passed the default lane and turned `UNAOS_SDW_RO=1 ./arroyo test` **red**,
because `qemu_await.py --settled` treats an unmatched REQUIRE as *not settled* — the opt-out capture
reached its end-of-run marker at line 2454 and the verb still called it
`truncated reason=short-witnesses:3`, then burned the whole 420 s wall. **A pin that reds a shipped
knob is a trap, not a gate.** The R59 assertion an alternation cannot carry is the FORBID:
`sdw-ro=0 wp-pin=enabled write-path=live -> sdhc=ro` — a default image, slider enabled, card
registered, refusing anyway, which no configuration makes correct. It is silent in both lanes.

Which consumer reads them is measured, not assumed: `x86_test_completion` runs
`qemu_await.py --settled` against `x86-test.spec` on **every** `./arroyo test`, whatever the knob
set — that is how the trap fired — so these pins are load-bearing even on the two replays above,
whose REPLAY spec `x86_pick_capture_spec` resolves to `x86-default.spec` under that knob set. Both
final replays came back **rc=0**, with `MBENCH PASS 6/6` on the replay spec and a `complete`
settled verdict that these pins are part of.

Go-red was measured in **both** directions against this arc's own captures, because a REQUIRE and a
FORBID fail in opposite ways: mutating the rw row's verdict token gives
`❌ MBENCH FAIL — 2/3 … FIRST-SHORTFALL x86-test.spec:217`, and pointing the FORBID at the pre-card
row the default capture really carries gives `❌ MBENCH FAIL — 3/3 required witnesses, 1 forbidden
hit(s)`. Both restore to `✅ MBENCH PASS` on both captures.

### 15.9.8 Artifact certification, and the third thing this arc learned from a gate

`banner-cert` certifies a feature by finding its witness token **in the artifact** with
`LC_ALL=C grep -a -o -F` — a fixed string, never a regex. That is the whole reason it can catch a
banner naming a feature the media does not carry (it caught `sdwrite` that way on its first armed
run, §15.6's neighbourhood). It also means **a witness that is not contiguous bytes cannot be
certified**, and this arc walked straight into that:

```text
feature=sdw-ro witness=:: SDHCPOST: posture sdw-ro=1 wp-pin=unread hits=0 -> MISSING
❌ banner-cert: the banner and the artifact DISAGREE — this media is red.
```

The refusing twin printed its two fields through `{}`. rustc splits a format string at every
placeholder, so `sdw-ro=1` existed nowhere in the binary — the gate was right and the line was
uncertifiable. The fix is the same trick §SDHCPOST already used for `sdhc=rw`/`sdhc=ro`: the row is
**one contiguous literal per polarity**, selected by `#[cfg]` and never `cfg!`. `#[cfg]` matters as
much as the literal does — `cfg!` compiles both arms, so the opt-out row's bytes would sit in every
default image and banner-cert would report a **LEAK**, a control string for a feature the banner did
not name. One literal per polarity means the artifact carries exactly the row it can print.

Measured on the two media (`./arroyo esp-x86`, and the same with `UNAOS_SDW_RO=1`):

| token | default | opt-out |
| :-- | --: | --: |
| `cmd25` | 3 | 3 |
| `cmd25 multi-block write` | 1 | 1 |
| `sdhc=rw` | **2** | **0** |
| `reason=wp-pin` | 1 | 0 |
| `sdw-ro=1 wp-pin=unread write-path=unread -> sdhc=ro reason=opt-out` | **0** | **1** |

`cmd25` in BOTH is the point of the design and not an oversight: `sdw` rides every x86 image now, so
an opt-out image carries the whole ladder and **refuses** — it is not an image that *cannot* write,
and a refusal reporting `no-write-path` would have misnamed itself. `sdhc=rw` in the default only is
"is this image capable of a writable card at all", answered off the artifact and never only off a
boot that may not have run. The `0` in the opt-out row's default column is the LEAK check.

`banner-cert` itself: default `ok=5 missing/leak=0`, opt-out `ok=6 missing/leak=0`.
