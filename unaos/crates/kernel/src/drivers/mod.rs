pub mod pci;
pub mod xhci;
// EHCI-1 scout: read-only EHCI reconnaissance probe (UNAOS_EHCISCOUT=1). x86_64-only; the whole
// module is unlinked when the knob is off, keeping media byte-identical.
#[cfg(all(target_arch = "x86_64", feature = "ehciscout"))]
pub mod ehci_scout;
// EHCI-3: the minimal EHCI HID driver (UNAOS_EHCIHID=1) — the 2012 rMBP internal keyboard/
// trackpad live on non-switchable EHCI-only ports. Knob off => unlinked, media byte-identical.
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
pub mod ehci;
// BATMON-1: Apple SMC polled key/value driver (UNAOS_SMC=1) — the 2012 rMBP battery monitor.
// x86_64-only; knob off => the module is unlinked and media byte-identical.
#[cfg(all(target_arch = "x86_64", feature = "smc"))]
pub mod smc;
// BCMA-RECON (GR20): read-only reconnaissance of the Broadcom WiFi radio (UNAOS_BCMARECON=1) —
// PCI class 0x02 SUBCLASS 0x80, the subclass every targeted walk in this kernel structurally cannot
// match, which is why the radio in the 2012 rMBP has never been looked at. Config reads + BAR0
// reads only. x86_64-only; knob off => the module is unlinked and media byte-identical.
#[cfg(all(target_arch = "x86_64", feature = "bcmarecon"))]
pub mod bcma;
pub mod block;
pub mod e1000;
// SDHC (milestone 2): the SD Host Controller driver on x86 — the 2012 rMBP's built-in PCIe card
// reader, which reaches a card WITHOUT xHCI and without USB Bulk-Only Transport. Milestone 1's
// read-only discovery witness still runs first and unchanged; milestone 2 then claims the function,
// resets the controller, programs bus power and the SD clock, and identifies the card. PIO only —
// no DMA, so the function's Bus Master bit is left as the firmware set it.
#[cfg(target_arch = "x86_64")]
pub mod sdhc;
// M6g: the BCM2711 EMMC2/SDHCI microSD driver backing the block layer on the bare-metal Pi 4.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
pub mod emmc2;

#[cfg(all(target_arch = "x86_64", any(feature = "nvidia-kepler", feature = "intel-ivb")))]
pub mod gpu;

// BENCH-RIDE: read-only knob-gated evidence probes riding the rMBP sitting boots (therm/pcilink/
// vrom). x86_64-only; all knobs off => unlinked, media byte-identical.
#[cfg(all(target_arch = "x86_64", any(feature = "thermprobe", feature = "pcilink", feature = "vromprobe")))]
pub mod bench_ride;

// AHCI (rmbp-ledger B89, first rung): the SATA host controller — READ-ONLY (UNAOS_AHCI=1). Enumerate
// implemented ports, IDENTIFY the disks, read sectors, publish under `BlockHandle::Ahci`. No WRITE
// opcode is compiled into this file and `install/` is never told about the handle (B91: an installer
// that could target the internal SSD is one slip from erasing Catalina). x86_64-gated because the
// enumeration seam is `arch::pci` config space; the FILE is arch-neutral in name and shape — AHCI
// exists on aarch64 boards too, and only `hba_take`'s BAR read is x86. Knob off => the module is
// never lexed (the `#[cfg]`-erased `pub mod` is the one case LAWS §5 names as byte-safe) and media
// are byte-identical. DECLARED LAST so the knob-off line numbering of every module above is
// untouched.
#[cfg(all(target_arch = "x86_64", feature = "ahci"))]
pub mod ahci;

// HDA (rmbp-ledger B127): the Intel High Definition Audio controller — the kernel's first audio
// line (UNAOS_HDA=1 for the census/reset/CORB-RIRB/widget walk, UNAOS_HDATONE=1 for the output
// stream). x86_64-gated because the enumeration seam is `arch::pci` config space; the FILE is
// arch-neutral in name and shape — HDA exists on other machines and the Pi's HDMI/PWM audio is its
// twin, not its replacement (LAWS §3, ONE OS). Knob off => the module is never lexed (the
// `#[cfg]`-erased `pub mod` is the one case LAWS §5 names as byte-safe) and media are
// byte-identical. DECLARED LAST, after `ahci` and for the same reason it was: the knob-off line
// numbering of every module above is untouched.
#[cfg(all(target_arch = "x86_64", feature = "hda"))]
pub mod hda;

// UVC (rmbp-ledger B143): the USB Video Class census + `VS_PROBE_CONTROL` negotiation
// (UNAOS_UVC=1) — the first time this kernel has read a descriptor out of the camera that has been
// on the EHCI bus of every boot it has ever taken. CONTROL TRANSFERS ONLY: no isochronous pipe, no
// VS_COMMIT_CONTROL, no SET_CUR on any VideoControl control (the file header says why each).
// x86_64-gated because its ONE call site is inside `drivers/ehci/mod.rs`, which is itself
// `target_arch = "x86_64"`-gated; the FILE is arch-neutral in name and shape — `parse` is a pure
// function over a descriptor slice and the transfer seam is a closure, so the day another board
// grows a USB host controller this driver is reached by one more call and no edit (LAWS §3, ONE
// OS). Knob off => the module is never lexed (the `#[cfg]`-erased `pub mod` is the one case
// LAWS §5 names as byte-safe) and media are byte-identical. DECLARED LAST, after `hda` and for the
// reason `ahci` and `hda` were: the knob-off line numbering of every module above is untouched.
#[cfg(feature = "uvc")]
pub mod uvc; #[cfg(feature = "sonde")] pub mod realsense_xu; #[cfg(feature = "uac")] pub mod usb { pub mod uac; } #[cfg(feature = "sonderec")] pub mod realsense_imu; // SONDE-RECORD-IMU (LEDGER SR491): the D435i IMU's HID interface (drivers/realsense_imu.rs), LINE-NEUTRAL append, before this comment; knob off => never lexed. // UAC1 (rmbp-ledger B706): the USB Audio Class 1 driver at drivers/usb/uac.rs, declared under its own `uac` knob (UACMIC B723, word moved at the fold 2e8a3cd1; `uac` implies `uvc`), riding the `uvc` knob's isochronous engine (LINE-NEUTRAL append, before this comment; knob off => never lexed). REALSENSE (LEDGER SR92): the D400 vendor extension unit as data (librealsense facts, cited). LINE-NEUTRAL append, before this comment; knob off => never lexed.
#[cfg(all(target_arch = "x86_64", feature = "nvme"))] pub mod nvme; // NVME (zenbook-ledger Z2, ZENBOOKNVME): the NVMe host controller, polled, rung 1 (probe, identify, the block registry `block::register_nvme`, `tests nvme`); x86_64 + `nvme` knob; knob off => never lexed.
#[cfg(target_arch = "x86_64")]
pub mod i8042; // ZENBOOKI8042 (zenbook-ledger Z3): the legacy i8042 PS/2 keyboard controller, a transport into the one boot-keyboard decoder `drivers::hidboot::decode_boot_keyboard` (the pump is still `ehci::service_ehci_hid`); x86_64 alone since HIDBOOTSHARED (B982) — it needs the decoder, not EHCI. Tail append.
#[cfg(target_arch = "x86_64")] pub mod mt7925; // ZENBOOKMT7925 (zenbook-ledger Z5): the MediaTek MT7925 Wi-Fi 7 S1 probe (drivers/mt7925.rs) — always-on x86 (LAWS §3 boot cold: a driver the board has is default-on); parks silently with no 14c3:7925/0717 in the PCI registry. Tail line, so no module above moves.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))] pub mod hidboot; // HIDBOOTARM (rmbp-ledger B1000): declared on aarch64 too — the aarch64 xHCI keyboard decodes through it under `Transport::Xhci`. HIDBOOTSHARED (rmbp-ledger B982): the ONE boot-keyboard decoder (drivers/hidboot.rs), moved out of drivers/ehci; EHCI, Bluetooth and the i8042 call it with a `Transport` label. x86_64 alone (the i8042 compiles without `ehcihid`). Tail line.
#[cfg(target_arch = "x86_64")] pub mod ec; // ZENBOOKEC (zenbook-ledger Z8): the ACPI embedded controller transport (drivers/ec.rs) — ECDT-located ports, RD_EC only, a 256-byte RAM census once at pci init on a positively identified non-Apple machine (`hw::gate(Probe::Ec)`), `tests ec` the fake-port KAT. Always-on x86 like mt7925; DECLARED LAST so no module above moves.
#[cfg(target_arch = "x86_64")] pub mod dwi2c; // ZENBOOKTOUCHPAD (zenbook-ledger Z14): the AMD FCH DesignWare I2C master (drivers/dwi2c.rs) — the fixed FCH pages identified read-only by IC_COMP_TYPE, a 1-byte-read bus census and the I2C-HID descriptor at a guess-table address, once at pci init on the Zenbook only (`hw::gate(Probe::I2c)`), each controller restored as found; `tests dwi2c` the fake-controller KAT. Always-on x86 like ec; DECLARED LAST so no module above moves.
pub mod masklock; // AHCIREGLOCK (LEDGER SR10337): the lock whose holder cannot be switched out (the disk registries, the root survey). Tail line, so no module above moves.
#[cfg(target_arch = "x86_64")]
pub mod diskcmd; // DISKSLOW (LEDGER SR10840): how long an SSD command may take, who holds the disk, what a miss costs.
#[cfg(all(target_arch = "x86_64", feature = "witness", any(feature = "ahci", feature = "nvme")))]
pub mod diskslow; // `tests diskslow` (SR10840)
#[cfg(target_arch = "x86_64")]
pub mod parktab; // who waits for a busy disk (SR10957)
