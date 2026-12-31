#![no_std]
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

#![cfg_attr(test, no_main)]
// abi_x86_interrupt is only used by the x86_64 interrupt handlers; gating it keeps the
// aarch64 build free of the "unused feature" warning.
#![cfg_attr(target_arch = "x86_64", feature(abi_x86_interrupt))]
#![allow(unsafe_op_in_unsafe_fn)]

extern crate alloc;

#[macro_use]
pub mod arch;

pub mod drivers; #[cfg(any(feature = "uvc", feature = "hda-tone"))] pub mod audio; // UAC1 (rmbp-ledger B706): the ONE audio sink seam (audio/mod.rs) — HDA internal | USB; LINE-NEUTRAL append, knob off => never lexed
pub mod fs;

// NET-PHY: the shared, arch-neutral smoltcp phy::Device adapter (SmoltcpPhy<N: RawNic>). Hosts the
// phy::Device / RxToken / TxToken boilerplate ONCE for every NIC seam — x86 smolnet (e1000e), aarch64
// net4 (RTL8168), aarch64 vnet (virtio-net). Lives at the crate root (NOT under a `net` module: the
// extern crate `net` would be shadowed). Gated on any net feature => vanishes with its smoltcp dep when
// all are off. See net_phy.rs / unaos/docs/dev/OS/08_NET/networking.md.
#[cfg(any(feature = "net4", feature = "vnet", feature = "smolnet", feature = "genet", feature = "net6"))] // NET6 joins the gate (LINE-NEUTRAL edit of the existing attribute): the shared aarch64 socket surface is a TAIL module of net_phy.rs.
pub mod net_phy;

// SOCK-1: the smoltcp Device adapter over the e1000e. x86-only + feature-gated so aarch64 and
// knob-off builds never see it (byte-identical). See smolnet.rs / unaos/docs/dev/OS/08_NET/networking.md.
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
pub mod smolnet;

// SNTP-X86: the shared, arch-neutral RFC 4330 SNTP reply parser + request builder. The x86 smolnet
// SNTP client (`smolnet::sntp_*`) renders civil time through it; the pi/genet PI-NET-16 client migrates
// onto it in a later fold. Pure no_std/no-alloc parser (all `pub`, so no dead-code warning where a given
// arch has no consumer yet — CORRECTED by SNTP-NET6: aarch64 HAS a consumer now, declared on the next line).
pub mod net_sntp; #[cfg(all(feature = "sntp6", feature = "net6", target_arch = "aarch64"))] pub mod net_sntp_client; // SNTP-NET6 (UNAOS_SNTP6=1): the aarch64 time CLIENT over the shared NET6 socket surface — the one wire that was missing on this board. Arch-neutral in content and NIC-AGNOSTIC by construction (it names no driver, no board, no register); the cfg matches `net_phy::net6`'s own, because that surface is where `open`/`bind`/`sendto`/`recvfrom` live. DEFAULT OFF and LINE-NEUTRAL — a cfg'd-out `pub mod` is never lexed and this statement adds no source line, so every knob-off image stays byte-identical (`./arroyo knoboff net6`). See net_sntp_client.rs.

// SOCK-8: the shared, arch-neutral DNS A-record query builder + response parser. The x86 smolnet resolver
// (`smolnet::resolve`) renders name lookups through it; the pi/genet PI-NET-14 client migrates onto it in a
// later fold. Pure no_std/no-alloc (all `pub`, so no dead-code warning where a given arch has no consumer
// yet). See net_dns.rs.
pub mod net_dns;

// WIFI-1: the BCM4331 firmware-load path (`UNAOS_WIFI=1`) — PCI-config identification of the AirPort
// radio (class 0x02 / subclass 0x80), cross-checked against the metal facts bcm4331.md §0 pinned,
// plus the user-supplied firmware SET located, validated and staged off the program-source FAT
// volume. Read-only in arc 1: no BAR mapping, no device MMIO, no association. x86_64-only (the radio
// is an rMBP part) and `wifi` is stripped by arroyo's `arm_features`, so arming it never shifts a
// Pi/Jetson media hash. Default OFF => the module and its three main-loop call sites vanish and every
// image is byte-identical to baseline. See wifi/mod.rs,
// docs/dev/OS/06_NETWORK_STACK/wifi_bcma.md and docs/dev/OS/06_NETWORK_STACK/bcm4331.md.
#[cfg(all(feature = "wifi", target_arch = "x86_64"))]
pub mod wifi;

pub mod allocator; pub mod dma; // DMAONEBODY (rmbp-ledger B992): the one DMA allocator's arch-neutral body (dma.rs); each arch memory.rs keeps its `dma_bus` / `dma_settle` hooks and re-exports it as `arch::memory::dma`. LINE-NEUTRAL fold, code first
pub mod shell;
pub mod shellux; pub mod help; // SHELLUX (R75) — line editor: history, Tab completion, control keys (new file, tail-neutral)
pub mod selftest;
pub mod tests; pub mod census; // QUIETBOOT (R80): census registry, same-line fold. R77 M3 — the desktop fixture registry and the `tests` verb

// ORIN-REBOOT (baton orin-6 §5.1 + the cold-boot ruling 2026-08-25): the arch-neutral POWER
// VERBS — `reboot` (warm) and `shutdown` (power off, cold-boot-ready). One word each on
// every UnaOS; the per-platform mechanisms (aarch64: PSCI SYSTEM_RESET / SYSTEM_OFF via SMC
// — invoke ATF/the firmware, never build power logic; x86 shutdown: the real ACPI S5;
// unwired slots: honest witnesses) live behind them. Witness families `[pwrreboot]` /
// `[pwrshutoff]`. See power.rs.
pub mod power;

// INSTALL-CORE: the storage-agnostic installer engine (GPT writer + FAT32 formatter + extent
// content-verify) over the arch-neutral `InstallTarget` trait. The engine is arch-neutral and
// compiles on both arches under `installdemo` (UNAOS_INSTALLDEMO=1); its witness `run_demo` is invoked
// only from the x86_64 boot path this arc (the QEMU scratch disk is x86). Default OFF => the module +
// its call site vanish and every image is byte-identical to baseline. See docs/dev/OS/10_INSTALL/.
// ORIN-INSTALL-1 (`install_target`) also needs the engine: the aarch64 microSD installer flow drives
// this same arch-neutral module, so either feature brings it in (its `run_demo` x86 witness stays
// `installdemo`-only; on an `install_target`-only build the module is compiled and driven from
// `arch::sdmmc_tegra`, no x86 witness call site).
// INSTALL-PI (`piinstall`) also needs the engine: the Pi 4 emmc2 microSD installer flow (crate::install::pi)
// drives this same arch-neutral module onto the seated card via `drivers::emmc2`, gated by the three-gate
// UNAOS_PIINSTALL family and reached from the aarch64 bare-metal boot path (no x86 witness call site).
#[cfg(any(feature = "installdemo", feature = "install_target", feature = "piinstall"))]
pub mod install;

// HASH: CRC-32/ISO-HDLC + SHA-256, arch-neutral and no_std. Lived at `install/hash.rs` until
// SELFHOST-2 needed the same primitives without dragging the installer engine in behind
// `installdemo`; `install` re-exports it, so every `crate::install::hash::…` call site is unchanged.
// Compiled only for the features that consume it — no consumer, no code.
// BT-BOND M1 joined this list: `fs/holocron.rs` stamps a CRC-32/ISO-HDLC over its header and over
// every record, and it uses THIS implementation rather than a private copy so that an image the
// kernel wrote is checkable by the same host tools (and the same `crc32fast` variant) the GPT writer
// and the gzip trailer check already agree with.
#[cfg(any(all(), // RING3ABI2 M1 (B333): UNCONDITIONAL — `SYS_GETRANDOM` is core ABI and its DRBG is SHA-256; the consumer list below is history
    feature = "installdemo",
    feature = "install_target",
    feature = "piinstall",
    feature = "selfhost",
    feature = "holocron", feature = "selfup", feature = "facet", feature = "login", feature = "ga10bprobe5", feature = "ahci", feature = "netring3" // AHCI (SMALLFIX-HASHCFG, rmbp-0915): an `ahci`-only build could not reach this module at all — the tree's ONLY SHA-256 — so AHCIBOOT fell back to FNV for its fixture; the SATA arc digests what it reads, so `ahci` joins the consumer list as ONE MORE TERM on the same line, no line moved. LOGIN: fs/users.rs CRC-32s its store and SHA-256s the credential. ORIN-SELFUP: selfup_tegra streams Sha256 over the payload + every staged file. FACET: `selfhost::inflate` CRC-32s every produced byte, so the PNG viewer's decoder pulls this module in with `selfhost` itself off — SAME-LINE append, no line moved. GA10B-PROBE5 (orin-0912b): the rung-5 firmware loader digests each vendor section IN the DMA window with this Sha256 — one more term on the same line, no line moved.
))]
pub mod hash; pub mod rand; #[cfg(feature = "netring3")] pub mod netring3; // SECLOGIN M5 (2026-09-22): the kernel's entropy source — RDRAND / RNDR where the CPU says so, a documented timer-jitter fallback elsewhere, the source SAID on the wire once per boot (`[rand] source=`). Gated on `login`, its one consumer today (`fs/users.rs`, itself `login`-gated at fs/mod.rs:105) and a member of `hash`'s own cfg list above, which `rand` builds on — the attribute above binds `hash` alone, so a bare `pub mod rand;` here compiled on every `hash`-less leg and redded 31 of them. A second consumer widens this one cfg. LINE-NEUTRAL fold onto hash's line so no panic::Location below it moves.

// SELFHOST-2 (`selfhost` / UNAOS_SELFHOST=1): the source tree is READABLE ON THE SHARD — mount the
// program-source volume, verify SRC.TGZ against SRC.SHA, then gunzip + tar-walk it and enumerate the
// members, all streaming and strictly read-only. Rung 2 of the self-hosting line whose rung 1 is
// SOURCE-ALONG (docs/dev/OS/10_INSTALL/source_along.md). Arch-neutral (it drives only `fs::fat` and
// `hash`), so it compiles on both arches; the witness call site is x86_64-only this arc because the
// packaged fixture is the x86 usb-storage image. DEFAULT OFF => module + call site vanish.
#[cfg(feature = "selfhost")]
pub mod selfhost;

// FACET (`facet` / UNAOS_FACET=1, also implied by `deskcascade`): the image viewer needs the RFC 1951
// DECODER and nothing else SELFHOST-2 owns — not the FAT source walk, not the tar walker, not
// `verify_source_once`. So with `selfhost` off this declares the ONE submodule, inline, and the file
// it names is the same `src/selfhost/inflate.rs` (a non-inline module inside an inline one resolves
// against the inline module's directory). Two properties this shape buys and the alternatives do not:
//
//   * the DECODER IS NOT COPIED. `video/facet.rs` calls `selfhost::inflate::zlib_inflate`, the
//     sibling of `gunzip` over the shared `deflate_body` — one back-reference implementation in the
//     tree, one place to audit, and SELFHOST-2's own fixture keeps covering the half FACET leans on.
//   * `UNAOS_SELFHOST=1` is unaffected in every configuration. The `not(feature = "selfhost")` guard
//     means the two declarations are mutually exclusive rather than duplicate, so an image with both
//     knobs armed gets the full module exactly as it does today, and an image with neither gets
//     nothing at all.
#[cfg(all(feature = "facet", not(feature = "selfhost")))]
pub mod selfhost {
    pub mod inflate;
}

// FLIGHT-RECORDER: capture the serial boot log into a bounded ring and flush it to UNAOS.LOG on the
// FAT boot volume, so a consumer who boots the vm-image with no serial capture can copy the log off
// the image afterward. x86-only (the capture tap lives in arch/x86_64/serial.rs); aarch64 unaffected.
#[cfg(target_arch = "x86_64")]
pub mod flight_recorder;

// RAST-1 / RAST-TEGRA: the `rast` software-rasterizer demo (spinning flat-shaded cube through the
// panel framebuffer path). The module is platform-neutral by construction — it draws only through
// the public `Screen` API — so it is `rast`-feature-gated (UNAOS_RAST=1) but NOT arch-gated: x86/virt
// (RAST-1), aarch64/virt (the QEMU-witnessable panel path), and aarch64/tegra (RAST-TEGRA, the Orin
// panel) all link the same code. Knob-off builds never link it (byte-identical, both arches). See
// docs/dev/OS/08_VIDEO/rasterizer.md.
#[cfg(feature = "rast")]
pub mod rast_demo;

// GUI-WITNESS M1: the boot-milestone recorder — a lock-light, heap-free ring of short milestone
// tags stamped with arch::ms(), written from existing milestone call sites and surfaced on GUI
// builds (where serial is silent and fbcon detaches) via the `bootlog` shell verb. Always linked;
// its record() calls are additive at each site.
pub mod bootlog;

// BPACE: the boot-phase TIMING ledger — bootlog's sibling, stamped with the free-running counter
// (rdtsc / CNTVCT) instead of the APIC tick, so it can measure the whole boot including everything
// that happens before `apic::calibrate`. Always linked, never gated: the ledger has to exist in the
// build that actually boots on metal.
pub mod bootpace;
pub mod perf; // PERFREVIEW (B443): the `[perf]` budget line at login

pub mod pal;
pub mod ui;
pub mod ui_status;
// DECRUD-2 (Peter, 2026-08-28: "i want that stuff out of the kernel") — `vug.rs` is GONE, and with
// it the `vug` / `vug wire` / `vug bebox` / `pulse` shell verbs and the `vugdemo` feature. DECRUD-1
// had put the module behind a default-OFF knob rather than deleting it, on the stated grounds that
// retiring three shell verbs was "a product call, not a cleanup call" (kernel-decrud.md §3.1 item 4).
// The product owner has now made that call. Ring 3 keeps the real implementations — `VUG.ELF`
// (crates/user-vug) and `PULSE.ELF` (crates/user-pulse), both staged into every kernel8 image, and
// both what the bench has actually been running. What the kernel loses is ~1.3 kloc of Ring-0
// fixed-point software renderer no boot path ever called.
//
// The shared pieces were never in this module by the time it went: the meter constants, the `PARKED`
// sentinel and the VUG-HONESTY `classify_load_scaled` rule live in `ui_status`, and DECRUD-1
// deliberately moved `parked_display_witness` there FIRST so a metal-earned falsifier could not ride
// a demo's knob. That move is why this deletion costs no witness.
// (`vugras`, declared below, is a separate hw-jetson instrument and is NOT part of this retirement.)
pub mod video;
pub mod clock;
#[cfg(feature = "logts")]
pub mod logts;
pub mod console;
pub mod termcolor; // TERMCOLOR (R75) — per-cell attributes + the escape parser
pub mod user;
pub mod splash; // FC-2 (GATE-FC2, 2026-09-15): measured as an instance — refs=3, ALL under target_arch="x86_64" (`bootpace.rs:168`, `main.rs:233`, `video/fbcon.rs:1554`) — and deliberately NOT gated here, because rmbp-ledger B6 ("Cross-arch splash: `splash.rs` stays, call sites x86-gated", open, Peter asked by name) owns this declaration. Registered in `scripts/fc2.registry`; B6's seat rules.
// VUGRAS (hw-jetson): the RAS localizer instrument riding the vug frame loop. Declared
// unconditionally (its public surface is knob-inert); the sweep call sites are tegra-lane.
pub mod vugras;
pub mod gui_watchdog;
// WEDGE-2: the last-words breadcrumb instrument for the TAB->focus-raise chain. ALWAYS declared (its
// public surface degrades to empty `#[inline(always)]` shims when the `wedge2` feature is off), so the
// call sites in `video/wm.rs` and the focus seam stay `#[cfg]`-free and arch-neutral — which is what
// makes this diff inheritable by the x86 tree. Knob-off is byte-inert.
pub mod wedge2;
// SERWIT-1: the serial staging ring — the arch-neutral half of "no line leaves the wire unaccounted
// for". Declared unconditionally (both arches' `_print` go through it and the panic escape hatch is
// not knob-gated); costs ~16 KiB of `.bss` and introduces no lock. See the module docs for the
// deadlock analysis that keeps the panic and WEDGE-2/WEDGE-4 breadcrumb paths unblockable.
pub mod serial_ring; pub mod serial_line; pub mod stacks; // SERIALLOCK M1 (2026-09-29): the line-level lock in front of `_print`; LINE-NEUTRAL fold.
// TERM_RING (MIDDEN_CONVERGENCE §3, M2): the bounded terminal OUTPUT transport between a producer and
// whatever task owns the console view. Built on `serial_ring::LineRing` — lock-free, alloc-free,
// drop-newest with a counted refusal — so a producer in an IRQ-masked or print-locked context can emit
// a console line without blocking and without allocating. Arch-neutral; costs ~15 KiB of `.bss`.
pub mod termring;
// R0 / rtwit: the WORST-CASE RULER — `[rtwit]` tail instruments (input→present latency, per-lock max
// hold, max interrupt-mask span). ALWAYS declared; its public surface degrades to empty
// `#[inline(always)]` shims and a zero-sized `HoldTimer` when the `rtwit` feature is off (or off-arch),
// so the hooks in `pal.rs`, `video/wm.rs`, `arch/x86_64/{syscall,mod}.rs` stay `#[cfg]`-free. Pure
// measurement: changes no scheduling/locking/present behaviour. Knob: `UNAOS_RTWIT=1`.
pub mod rtwit;
// DEADMAN: the instrument that survives the wedge — `[deadman]`, one line per second driven from the
// APIC timer ISR, emitted UNCONDITIONALLY (including all-zero) so silence is distinguishable from
// idleness. Every other x86 instrument is emitted BY the render-service pass, so when that pass
// stopped in metal boot 11 the evidence of it stopping stopped with it. ALWAYS declared; its public
// surface degrades to empty `#[inline(always)]` shims when the `deadman` feature is off (or off-arch),
// so the hooks in `arch/x86_64/interrupts.rs`, `drivers/ehci/mod.rs` and `video/wm.rs` stay
// `#[cfg]`-free. Reads only atomics plus one `try_lock`; never takes a lock the compositor can hold.
// Knob: `UNAOS_DEADMAN=1`.
pub mod deadman;
// R1 / rtpi: the PRIORITY-INHERITANCE witness — `[rtpi]` (donation events, max priority jump,
// transitive-chain depth, live leak gauge). Unlike `rtwit` (a pure ruler declared unconditionally),
// the mechanism this witnesses CHANGES scheduling and every one of its call sites is
// `#[cfg(feature = "rtpi")]`-gated, so the module has NO knob-off consumer — declaring it only under
// `rtpi` keeps a knob-off build free of even the shim's symbols, which is what makes the unarmed
// kernel BIT-identical (its `.text`/`.rodata`/`.data` and the relocated pointers in `.data.rel.ro`
// are all unchanged, not merely functionally inert). Within the feature the real impl is still
// x86-only; an aarch64 `rtpi` build gets the inline shim. Knob: `UNAOS_RTPI=1`.
#[cfg(feature = "rtpi")]
pub mod rtpi;

// VUGSPREAD (PARITY.md §6.6c) — the arch-neutral POLICY of the work-stealing repair: the per-victim
// steal floor and the escalating per-task cooldown brake. It was `const`s and `fn`s inside
// `arch/x86_64/sched.rs`, which is exactly why the Pi never got the repair; lifted here so both
// schedulers call ONE definition instead of drifting copies. Declared unconditionally and carrying
// no state — it is `const fn` arithmetic over its arguments, so nothing is linked that is not used.
pub mod sched_spread; #[cfg(any(feature = "aarch64_el0", target_arch = "x86_64", all(target_arch = "aarch64", feature = "desktop_firmware")))] /* ARMNOEL0: the codec is arch-neutral; the aarch64 desktop without EL0 needs it for the kernel prefs fulfiller */ pub mod bus; #[cfg(all(feature = "busreg", any(feature = "aarch64_el0", target_arch = "x86_64")))] pub mod bus_route; // BUSX86 (ROADMAP §3b, 2026-09-22): the on-UnaOS SMessage v1 CODEC — the SAME lift, one arc later, and for the same reason VUGSPREAD gives above. `bus.rs` sat under `arch/aarch64/` and said "aarch64-only; zero x86 surface" in its own header, which made SYS_MSEND/SYS_MRECV a board-split of the PROGRAM story (LAWS §3: ONE OS; R16) — the rMBP desktop's EL0 programs had no bus to speak on. The module names no register, no board and no arch: it is frame layout, decode ceilings and the frozen UnaOS-NATIVE v1 goldens, so `git mv` to the crate root is the whole port (history follows the file; `arch/aarch64/mod.rs` keeps five comment lines where its `pub mod bus;` stood, so no panic `Location` in THAT file shifts). The cfg is the UNION of the two arches' EL0 conditions, not a new knob: aarch64 keeps `aarch64_el0` (the gate syscall.rs is under — an aarch64 build with no EL0 has no transport to carry a frame), x86 compiles it unconditionally exactly as x86 compiles SYS_OPEN/SYS_READ (ring 3 is not optional there). ⚠ LINE-NEUTRAL fold onto sched_spread's line: a `pub mod` on its own line would shift every Location below it in this file. The KATs (`bus_codec_selftest` / `bus_codec2_selftest`) are the spec of record and are byte-unchanged by this move — both arches now run them every boot.

pub fn init() {
    arch::init();
}



pub fn hlt_loop() -> ! {
    arch::hlt_loop()
}

pub fn hlt() {
    arch::hlt()
}

// NETFETCH: the pure URL / request-line / response-head half of the shell `fetch` verb (x86 smolnet lane).
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
pub mod net_fetch;
// SNTPDRV M1: the arch-neutral NET drive seam (`net_tick::service_tick`). NOT named `net`: the extern
// crate `net` (a dependency) would be shadowed by a crate-root module of that name. Tail statement,
// so no existing line moves.
#[cfg(any(all(feature = "smolnet", target_arch = "x86_64"), all(feature = "net6", target_arch = "aarch64")))]
pub mod net_tick;
// PREFS (rmbp-ledger B300): the kernel side of Principia's ONE preference store (prefs_core shared core); both arches. Tail statement, so no existing line moves.
pub mod prefs;
// LUMENAPP (rmbp-ledger B323): `tests lumen`, the ring-3-free fixture for the one-program Lumen (APPS/LUMEN.ELF). Tail statement, so no existing line moves.
#[cfg(feature = "lumen")]
pub mod lumen;
// EXECNAME (rmbp-ledger B322): `tests exec`, the bare-name resolve + launch-note witness over the staged x86 programs. Tail statement, so no existing line moves.
#[cfg(target_arch = "x86_64")]
pub mod execname;
// PROFILE (rmbp-ledger B331): the sampling profiler (`prof` verb, `tests prof`). Runtime-armed, off by default; tail statement, so no existing line moves.
pub mod prof;
// SETTINGSBUS (rmbp-ledger B337): the kernel's preference CLIENT — the desktop speaks Principia's bus verbs (relayed to PREFS.ELF when it owns them, else the kernel fulfiller), PrefChanged to the window. The bus cfg. Tail statement, so no existing line moves.
#[cfg(any(feature = "aarch64_el0", target_arch = "x86_64", all(target_arch = "aarch64", feature = "desktop_firmware")))] // ARMNOEL0: arch-neutral client; without EL0 (no busreg) every verb falls to the kernel fulfiller
pub mod prefs_client;
#[cfg(not(any(feature = "aarch64_el0", target_arch = "x86_64", all(target_arch = "aarch64", feature = "desktop_firmware"))))] // KNOBOFF (seat, 2026-10-26): the aarch64 leg with no EL0 and no desktop has no prefs bus — the client's unconditional readers (locale, keyring) see a store that answers nothing
pub mod prefs_client { use alloc::{string::String, vec::Vec}; pub fn sys_text(_k: &str) -> Option<String> { None } pub fn sys_set(_k: &str, _v: crate::prefs::PrefValue) {} pub fn relay_tag(_tag: u8, _prin: [u8; 32], _body: &[u8], _wait_ms: u64) -> Result<(i32, Vec<u8>), i64> { Err(-38) } }
// SELFDIAG (rmbp-ledger B324, R82): the boot log on disk (`bootwit`) and the diagnosis program's kernel half —
// `tests selfdiag` (`selfdiag`); the path door itself is `fs::pathauth`, every build (PATHAUTH SR10251). Tail statements.
#[cfg(feature = "selfdiag")]
pub mod bootwit;
#[cfg(feature = "selfdiag")]
pub mod selfdiag;
// RING3ABI2 (rmbp-ledger B333): the SYS_WHOAMI record and `tests ring3abi` (args page, getrandom, the ELF windows). Tail statement, so no existing line moves.
#[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
pub mod ring3abi;
#[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
pub mod elfwit;
// HOLOCRON2 (rmbp-ledger B355): the kernel's small part of the metal secrets handler — SYS_KDF's body, the login launch of APPS/HOLOCRON.ELF, `tests holocron`. Tail statement, so no existing line moves.
#[cfg(feature = "lumen")]
pub mod keyring;
// WINDOW2 (rmbp-ledger B361, R85): `tests window` — the 64 MiB ring-3 window, the 64 MiB fixed-image window, the static-PIE LLD.LNX, Argon2id in ring 3. Tail statement, so no existing line moves.
#[cfg(target_arch = "x86_64")]
pub mod window2;
// INSTALLBARE (rmbp-ledger B364, R86): the boot's one phase gate (Setter / LoginScreen / Desktop), read by every starter. Tail statement, so no existing line moves.
pub mod boot;
// CONSOLEFIX (rmbp-ledger B365, R65): the tracer's and the raw-key echoes' redaction over `midden_core::secret_from`, the `tests pwwire` wire tap. Tail statement, so no existing line moves.
pub mod pwwire;
// LOGINFURN (rmbp-ledger B374, R88): the bare login, the console's boot-text prefill, `tests loginfurn`. Tail statement, so no existing line moves.
pub mod loginfurn;
// FLIGHTRING (rmbp-ledger B400, R88): the one rolling ring of the boot's text (both arches) and the console's scroll-back over it, `tests flightring`. Tail statements, so no existing line moves.
pub mod boot_ring;
pub mod flightring;

// WINDOWCAP3 (rmbp-ledger B399, R90): `SlotVec` — per-address-space sidecars keyed by slot, heap-grown, no `[_; USER_SLOTS]`. Tail statement, so no existing line moves.
pub mod procslot;

// STACKGUARD2 (rmbp-ledger B403): the holder registry a stack-overflowed task's locks are released from. Tail statement, so no existing line moves.
pub mod lockowner;

// DIALOG2 (rmbp-ledger B404): the spawn's explicit ORIGIN (glass / door / system). Tail statement, so no existing line moves.
pub mod origin;
// LOCKREG (rmbp-ledger B414): the ONE kernel spin lock type (`sync::Mutex`, over spin's) and its holder registry. Tail statement, so no existing line moves.
pub mod sync;
// SMALLFIX3 (rmbp-ledger B416): the fold's unique-code checks, the fixture arcs for `tests list` / `help tests`, `tests smallfix3`. Tail statement.
pub mod smallfix3;
// SHELLTASK (rmbp-ledger B458): the shell's dispatch on its own task; the render task composes only. Tail statement.
pub mod shelltask;
// SMALLFIX4 (rmbp-ledger B466): `tests smallfix4` — the wave's minted codes unique, a path launch's name. Tail statement.
pub mod smallfix4;
// SMALLFIX5 (rmbp-ledger B480): `tests smallfix5` — the merge19 wave's small owed items, read back. Tail statement.
pub mod smallfix5;
// DOORHEADLESS (rmbp-ledger B487): the serial door's headless console on SHELLTASK's job task. Tail statement.
pub mod serialdoor;
// HIDSTALL (rmbp-ledger B485, R103): the pointer's halt, stall and dock-release counters and `tests hidstall`. Tail statement.
pub mod hidstall;
// LOADERSTALL (rmbp-ledger B490): the loader's stage record read back — `:: LOADER:` and `tests loader`. Tail statement.
#[cfg(target_arch = "x86_64")]
pub mod loaderstage;
// SMALLFIX6 (rmbp-ledger B495): `tests windowcap`, `tests smallfix6` — flight 26's small reds, read back. Tail statement.
pub mod smallfix6;
// SMALLFIX7 (rmbp-ledger B501): `tests smallfix7`, `tests prtscr` — flight 27's small reds. Tail statement.
pub mod smallfix7;
// QUEUESLEEP (rmbp-ledger B512, R103 §2): `tests queuesleep` — the input path on an idle desktop, then one key, timed. Tail statement.
pub mod queuesleep; #[cfg(all(target_arch = "x86_64", feature = "wc"))] pub mod sessionwedge; #[cfg(all(target_arch = "x86_64", feature = "wc"))] pub mod tests_watch; // TESTWATCH (rmbp-ledger B532 QUEUEWEDGE): a running `tests` verb watched from a sibling core. SESSIONWEDGE (rmbp-ledger B525): the usb-pump's liveness stamp, the PUMPWEDGE watch that prints without the pump, `tests sessionwedge` (LINE-NEUTRAL fold, code first)
#[cfg(all(feature = "midden", any(target_arch = "x86_64", feature = "aarch64_el0")))] pub mod middenapp; // ARMTESTS (orin-ledger A109): aarch64 too, through the arch's launch facade. MIDDENTWIN (LEDGER SR75): `tests midden` — APPS/MIDDEN.ELF, the ring-3 shell over midden_core, driven and read back. Tail statement, so no existing line moves.
// AETHERMETAL (LEDGER SR66): `tests aether` — APPS/AETHER.ELF (the browser as a ring-3 program) validated, spawned, its page report read. Tail statement, so no existing line moves.
#[cfg(all(feature = "aether", any(target_arch = "x86_64", feature = "aarch64_el0")))] // ARMAETHER (orin-ledger A110): aarch64 too, through the arch's launch facade (ARMTESTS A109); an aarch64 build with no EL0 loader has no `arch::syscall` to spawn through.
pub mod aether;
#[cfg(all(feature = "una", any(target_arch = "x86_64", feature = "aarch64_el0")))] pub mod unaapp; // ARMTESTS (orin-ledger A109): aarch64 too, through the arch's launch facade. UNAMETAL (LEDGER SR90): `tests una` — APPS/UNA.ELF, the ring-3 IDE (tree + edit_core editor + midden_core console), driven and read back. Tail statement, so no existing line moves.
#[cfg(feature = "sonde")] pub mod sonde; // REALSENSE (LEDGER SR92, R112): `tests sonde` — the D435i census fixture (three streaming functions, the depth XU, the HID interface), the XU/HW-monitor builders, and the boot's D400 record read back. Tail statement, so no existing line moves.
// POINTERFEEL (rmbp-ledger B535, R103 §2): `tests pointerfeel` — the trackpad's real report stream under a finger, its gaps named by holder; the mode re-assert bound; the login gap's holder. Tail statement, so no existing line moves.
pub mod pointerfeel;
// RING3PIPE (rmbp-ledger B609): a launcher reads its child's console output — the arch-neutral pipe table `SYS_SPAWN_PATH`'s SPAWN_PIPE and `SYS_PIPE_READ` meet in. Tail statement, so no existing line moves.
pub mod pipe; #[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))] pub mod handle; #[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))] pub mod startinfo; #[cfg(all(feature = "witness", any(target_arch = "x86_64", feature = "aarch64_el0")))] mod nativefilewit; #[cfg(all(feature = "stria", any(target_arch = "x86_64", feature = "aarch64_el0")))] pub mod striaapp; // STRIAMETAL (LEDGER SR139): `tests stria` — APPS/STRIA.ELF (Stria, the A/V handler, as a ring-3 program) validated, spawned on the staged TEST.WEBM, its end line read back; both arches through the launch facade (ARMTESTS A109). SAME-LINE fold, so no existing line moves.
// HWREPORT (rmbp-ledger B725): `hw::census` — every device the kernel enumerated, read from the drivers' registries; Settings > About lists it, `tests hwreport`. Tail statement, so no existing line moves.
pub mod hw;
pub mod frames; // BIGWIN F1: the physical-frames allocator (granule bitmaps, split-granule page maps), both arches. Tail statement, so no existing line moves.
// MEMROOM (SR10268, BP-ring3-20): the budget every ring-3-sized kernel allocation asks first (window, test cap, global term per pool). Tail statement, so no existing line moves.
pub mod usermem;
// CALLOUT (SR10671): the kernel's calls out to desktop code, by registered function. Tail statement, so no existing line moves.
pub mod callout;
pub mod futex; // NATIVETHREADS: the wait table, both arches
#[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
pub mod threads; // NATIVETHREADS: the thread calls, both arches
#[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
pub mod usermap; // NATIVEMEMORY: the memory calls, both arches
#[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
pub mod bigimage; // NATIVEMEMORY: program files of any size
#[cfg(all(feature = "witness", any(target_arch = "x86_64", feature = "aarch64_el0")))]
pub mod nativetest; // NATIVETHREADS: `tests nativethreads`
// WAITPID: `tests waitpid` — APPS/WAITPID.ELF as the parent and as every child it waits for. Tail statement, so no existing line moves.
#[cfg(all(feature = "witness", any(target_arch = "x86_64", feature = "aarch64_el0")))]
pub mod waitpidwit;
#[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
pub mod waitpid; // the records SYS_WAIT_PID reads
#[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
pub mod childio; pub mod hostname; #[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))] pub mod stop; // SYS_SPAWN_REQ, SYS_PIPE, SYS_POLL; SYS_STOP_HANDLE, SYS_STOP
#[cfg(all(feature = "netstack", any(target_arch = "x86_64", feature = "aarch64_el0")))]
pub mod netstack; // NATIVENET: the sockets of una-abi 121 to 132
