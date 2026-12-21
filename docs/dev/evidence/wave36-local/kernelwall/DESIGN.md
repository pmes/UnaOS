# GATE-KERNELWALL — DESIGN (SR10264, R142)

Base: `origin/exec-keeper-trunk` 99a98dab6, branch `exec-kernelwall`. Author: the local executor, 2026-12-14.
The rule (Peter, R142): "only kernel stuff goes in the kernel". The enforcer's order (Peter, R142): "build should
go red if anything even remotely similar happens with the kernel". This design is the seat's reading of both.

## ALIGN — today's tree, each claim with its place

1. **How a host gate is wired.** `unaos/arroyo:14977` `GATES_SET` is the list `name:path`; `_gates_one`
   (`arroyo:15002`) runs one gate, its argument picked by the `case` at `arroyo:15008-15021` (python gates get
   `TMPDIR` pinned into `unaos/target/gates-tmp`), and prints `gate=<n> rc=<n> <last line of its log>`.
   `gates()` (`arroyo:15062`) runs the whole set; `./arroyo check` (`arroyo:15301` → `check_both`, `arroyo:9090`)
   calls `gates` at `arroyo:9641` and fails check on any non-zero gate rc. `./arroyo gates --selftest`
   (`gates_selftest`, `arroyo:15081`) copies the tree to a scratch dir, plants one defect per gate with
   `_gates_plant` (`arroyo:15031`), needs a non-zero rc whose log names the plant, and deletes
   `kernel/src/video/zz_gateplant_*.rs` after each plant (`arroyo:15101`). A new gate is therefore: one
   `GATES_SET` entry, one `case` arm, one `_gates_plant` arm.
2. **House shape of a gate.** `unaos/scripts/lock-type.py` (171 lines): imports the Rust lexer `lex` of
   `tools/neutral-check.py:56` (comments dropped, string bodies yielded apart from code), runs its own
   `--selftest` fixture before any verdict, exit 0 clean / 1 red / 2 NO VERDICT, controls (>= 200 files, the
   lexer imports). `arch-check.py` + `arch.baseline` (shrink-only key list, stale key = red) and
   `charter-check.sh` + `charter.registry` are the registry pattern; `arch-check.py`'s `known_ids` reads
   `| R<n> |` rows of `docs/dev/RULINGS.md` to resolve a cited ruling.
3. **The kernel's dependency tables.** `unaos/crates/kernel/Cargo.toml` (4075 lines) has three dependency
   tables: `[dependencies]` at :3927, `[target.'cfg(target_arch = "aarch64")'.dependencies]` at :4040,
   `[target.'cfg(target_arch = "x86_64")'.dependencies]` at :4061. 50 dependency lines (cargo metadata), 47 distinct packages
   (`smoltcp` is in both target tables; `unafs` and `geode_core` too, optional on x86 only). 15 are
   `optional = true` and reached only through `[features]` (`dep:` or the implicit feature). No `build =`, no
   `[lib]`/`[[bin]]` path, no `build.rs` (`ls unaos/crates/kernel` = Cargo.lock Cargo.toml README.md
   pi-baremetal.ld src). No dependency is renamed (`package =`): `cargo metadata` shows no `rename` on any
   kernel dependency.
4. **The workspace.** `unaos/Cargo.toml:1-21` — members builder, boot-info, bootloader, kernel, una-abi, net,
   rast, xusb-fw; `exclude = ["libs"]`; no `[patch]` or `[replace]`. `unaos/.cargo/config.toml` is one empty
   line (corrected in Round 2 item 11: the repo root and the kernel crate carry their own `.cargo/config.toml`). The shared cores live in `unaos/libs/**` as path dependencies.
5. **The closure is readable offline in 0.1 s.** `cargo metadata --format-version 1 --offline --all-features`
   from `unaos/` ran rc=0 in 0.103 s wall here. The kernel's non-dev closure, all features, both target tables:
   71 packages (68 distinct name+source: `spin` 0.12.3 and 0.9.9, `volatile` 0.6.1 and 0.4.6, `bitflags` 2.x and
   1.3.2). Beyond the 47 direct (24 more): bit_field, bitflags, const_fn, rustversion (via x86_64); byteorder, heapless,
   hash32, stable_deref_trait, managed (via smoltcp); lock_api, scopeguard (via spin); spinning_top (via
   linked_list_allocator); libm, thiserror, thiserror-impl, proc-macro2, quote, syn, unicode-ident (via unafs;
   the last five are build-time proc-macro crates); raw_core, svg_core (via pixel_core). Of note:
   `pixel_core -> vp8_core` and `svg_core -> font_core`, so a video decoder and the outline font engine are in
   every kernel build through the non-optional `pixel_core`, whatever `videoplayer` says.
6. **The files.** `find unaos/crates/kernel/src -type f` = 443 files, all `.rs`, 626,543 lines.
   `video/vplay.rs` is 5,392 lines at this base (the brief's "over 6,000" is another line's count),
   `video/player.rs` 2,450, `video/wm.rs` 34,128.
7. **Code from outside kernel/src.** `#[path]` attributes: 8, every target inside `kernel/src`
   (`help.rs:256`, `prefs_client.rs:757`, `arch/aarch64/ga10b_ignite.rs:60`, `drivers/ehci/bthid.rs:2865-2871`,
   plus the two declared at `hda.rs`/`ahci.rs` tails). `include!`/`include_str!`/`include_bytes!` in code with a
   target outside `kernel/src`: `tests.rs:2901-2902` (`../../../arroyo`, `../../../scripts/k8-reach.registry`,
   `../../../builder/src/main.rs`), `fs/appres.rs:44` (`res/generic/generic.unares`), `drivers/mt7925.rs:57`,
   `drivers/gpu/kepler_ucode.rs:81`, `wifi/firmware.rs:172` (firmware `.pins`), `arch/aarch64/syscall.rs:3327`
   (`concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/user_blob.bin")`, the ring-3 user blob). The
   `include_bytes!` lines of `prefs_client.rs:415-434`, `tests.rs:2882-2894` and `shell.rs:362` read kernel/src
   files.
8. **Rulings.** `docs/dev/RULINGS.md` at this base: highest table row R133. `origin/exec-rmbp-branchreg`:
   R134, R136, R137 visible here; the cloud seat holds R138-R141 on its own line (1a9da2300). The seat takes
   **R142** and leaves 138-141 unused in this tree (the RULINGS merge is a union).
9. **Uses (first code use, comments and strings stripped by `tools/neutral-check.py`'s lexer)** — one per
   direct dependency, in the table below.

## The design

### Files the gate owns (and the only files it reads)

- `unaos/scripts/kernelwall-check.py` — the gate. Reads: its two files below, `unaos/crates/kernel/Cargo.toml`,
  `unaos/Cargo.toml`, `unaos/.cargo/config.toml` and the repo's `.cargo/config.toml` if present, every file
  under `unaos/crates/kernel/src`, the source trees of path dependencies (to count lines),
  `docs/dev/RULINGS.md` (rulings resolve) and `docs/dev/QUEUE.md` (queue row ids resolve), and the output of
  `cargo metadata --format-version 1 --offline --all-features` run from `unaos/`. It reads no other gate's
  registry (not ledger-check's `*_REG`, not `exec-branches.txt`, not any cloud-seat registry).
- `unaos/scripts/kernelwall.registry` — the closed list: one row per dependency in the closure, one per file
  under kernel/src, one per crossing, one per outside include, one total line.
- `unaos/scripts/kernelwall.seed` — the debt inventory of 2026-12-14 (every APP-DEBT row and crossing as
  seeded, with its seeded ceiling). FROZEN: its sha256 is a constant in the script; a seed edit without the
  constant is RED `seed changed`, so the seed can only move with a visible edit of the gate itself.

### Registry rows (one line each; ` -- ` then the reason, required, non-empty)

```
dep   <package> <source> KERNEL [lines=<n>] cite=<kernel/src file>[:<line>] -- <why the kernel needs it>
dep   <package> <source> APP-DEBT owner=<KEY> queue=KWOUT-<KEY> ruled:R<n> cite=<file>[:<line>] -- <what it is>
via   <package> <source> parent=<registered package> -- <what it is>
file  <path under kernel/src> KERNEL lines=<n> -- <why it is kernel business>
file  <path under kernel/src> APP-DEBT ceiling=<n> owner=<KEY> queue=KWOUT-<KEY> ruled:R<n> -- <what it is>
cross <KERNEL file> <APP-DEBT crate> count=<n> ruled:R<n> -- <why the kernel file touches it today>
include <file> <target as written> -- <what it carries>
total app-debt-lines=<n>
```

`<source>` is `crates.io` (the crates.io index) or `path:<repo-relative dir>`. Any other source (git, another
registry, a `[patch]`ed path) is RED and has no row form.

### A. Dependency wall (direct)

From `cargo metadata`, the kernel package's `dependencies` (every kind but `dev`, every target table, optional
ones included because `--all-features`). For each: the package must have a `dep` row with the same package name
AND the same source; a dep whose dependency key differs from the package name (`foo = { package = "bar" }`) is
RED `renamed`, with no row form (the symbol wall keys on the crate's extern name). A row's
`cite=` file must exist under kernel/src and its code must name the crate (or the cite is
`unaos/crates/kernel/Cargo.toml` for a dependency with no use, today `volatile`). APP-DEBT rows need `owner=`, a
`queue=` id that occurs in `docs/dev/QUEUE.md`, and `ruled:R<n>` naming a live `| R<n> |` row of RULINGS.md.
**R142 registers the seeded debt only**: an APP-DEBT row (dep, file or crossing) that is not in the seed must
cite a ruling other than R142, and that ruling must resolve. A seeded APP-DEBT name reclassified KERNEL must
carry `ruled:R<n>` (not R142) that resolves: reclassifying debt is Peter's word, never a registry edit alone.
APP-DEBT prints every run (count, list); `UNAOS_KERNELWALL_STRICT=1` turns every APP-DEBT row present in the
tree RED. A row for a dependency that is no longer present is RED `stale`.

### B. Transitive wall

Every package of the closure that is not a direct dependency needs a `via` row (name + source) whose `parent=`
is a registered package that really depends on it in the resolve graph. A crate first reaching the kernel
through an existing dependency is RED `unregistered crate`. A `via` crate inherits debt when every path to it
runs through an APP-DEBT package (printed in the debt list, e.g. `svg_core`, `raw_core`). Version-only changes
of a registered crates.io crate are not this gate's (tools/deps-audit owns versions).

### Manifest shape (closes build.rs, patch, source replacement, lib path)

RED, no row form: `unaos/crates/kernel/build.rs` exists or the kernel `[package]` has `build =`; a `[lib]` or
`[[bin]]` table with `path =` in the kernel manifest; a `[patch` or `[replace]` table in `unaos/Cargo.toml` or the
kernel manifest; `[patch`, `[source` or `paths =` in `unaos/.cargo/config.toml` or `<repo>/.cargo/config.toml`.

### C. File wall

Every file under kernel/src (any extension) needs a `file` row. A new file is RED `unregistered file`; a row for
a file that is gone is RED `stale`. APP-DEBT rows carry `ceiling=` = today's line count: lines > ceiling is RED
`grew`; lines < ceiling is RED `shrank: write ceiling=<n>` (the ratchet, same commit). The `total` row is the sum
of APP-DEBT lines with the same ratchet, and can never exceed the seed's total. KERNEL rows carry `lines=`; a
KERNEL file grown past `lines + max(200, lines/4)` is RED `grew past its registration: re-register lines=<n>`
(this is the tripwire for app code pasted into a kernel file: it cannot pass silently, it needs a visible
registry edit). KERNEL path dependencies carry `lines=` (the `.rs` lines under the crate dir) with the same
tripwire, so app code moved into `crates/net` or `una-abi` is seen too.

### D. Symbol wall

In every KERNEL file's code (comments and strings stripped by the lexer), each mention of an APP-DEBT crate's
extern name (`<crate>::`, `::<crate>::`, `use <crate>`, `extern crate <crate>`, and the alias of any
`use <crate> as <alias>` counted as the crate) is counted. A KERNEL file naming an APP-DEBT crate without a
`cross` row is RED `app-debt crate <c> used from KERNEL file <f>`; a count above the row's `count=` is RED; below
it, RED `lower count=<n>` (ratchet). APP-DEBT files may use APP-DEBT crates freely (that is the debt). Today 13
crossings (table below). A crossing not in the seed needs a ruling other than R142.

### Includes

Every `include!` / `include_str!` / `include_bytes!` in code, and every `#[path = "…"]`, is resolved against the
including file's directory. A target outside kernel/src (or not a literal) needs an `include` row keyed by the
including file and the argument as written; a new one is RED. `#[path]` or `include!` (code, not data) to a
target outside kernel/src is RED with no row form: code that compiles into the kernel lives in kernel/src
where the file wall sees it.

### E. Self-test (runs first on every gate run; a failure is NO VERDICT, exit 2)

An in-memory model (a fake metadata graph, file map, registry, seed and ruling set) that is green as built,
then one mutation per case, each must be RED and name its token: new direct dependency; new transitive crate;
new file; APP-DEBT file +1 line; APP-DEBT file -1 line without the ceiling lowered; APP-DEBT crate used from a
KERNEL file; a crossing count +1; APP-DEBT row with no ruling; with an unresolved id; a non-seed APP-DEBT row
citing R142; a seeded APP-DEBT row reclassified KERNEL without a ruling; a deleted row for a present dependency;
a renamed dependency; a git source; a `[patch]` table; a `build.rs`; an outside `include!`; an outside
`#[path]`; a new outside `include_bytes!`; a KERNEL file past its tripwire; a tampered seed; strict mode with
debt present. A control: the unmutated model is green and prints debt.

### F. Wiring, speed, verdicts

`GATES_SET += kernelwall:unaos/scripts/kernelwall-check.py`, `_gates_one` arm `kernelwall) e=("$R") ;;`,
`_gates_plant` arm writing `kernel/src/video/zz_gateplant_kernelwall.rs` (token `zz_gateplant_kernelwall`;
the existing cleanup at `arroyo:15101` removes it). `./arroyo check` runs it through `gates` (`arroyo:9641`).
Exit 0 green (debt printed) · 1 RED · 2 NO VERDICT: `cargo` absent, `cargo metadata --offline` fails or times
out (30 s), the closure lacks `unaos-kernel` or has fewer than 40 packages, the scan finds fewer than 200 files
or no `main.rs`, the lexer does not import, the registry or seed does not parse, the self-test fails. NO VERDICT
prints its reason and is a FAIL under `gates` and `check` (rc 2 ≠ 0). Expected run time: metadata 0.1 s, lexing
443 files ~4 s (lock-type.py's measured 4.4 s for the same walk).

Output, last two lines:
```
KERNELWALL: PASS|RED (<n> findings) — debt: <n> deps, <n> files, <n> lines (strict: off|on)
GATE-KERNELWALL: deps=<n> kernel=<n> app-debt=<n> files=<n> app-debt-files=<n> app-debt-lines=<n> red=<n>
```
(`deps` = direct dependencies, `kernel`/`app-debt` their classes; a second census line before them gives the
closure, via, crossings and includes counts.)

### Holes (the measurer's list; closed or named)

| way in | status |
|---|---|
| `#[path]` to a file outside kernel/src | WRONG as first written (two exist: sbc_core's encoder, the bootloader's kelfsha.rs; see Build and Round 5): RED past the seed, the two seeded ones ratcheted |
| a `build.rs` (or `build =`) generating code | RED for the kernel crate: RED, no row form. A path dependency's own build.rs runs inside that registered crate; its growth is seen by the crate `lines=` tripwire, not its generated output (named, partial) |
| `include!` of code outside kernel/src | RED past the seed (targets resolved with realpath in Round 5); data includes need a row |
| a workspace `[patch]` / `[replace]` / `.cargo` source replacement | NOT CLOSED as first written: only three configs were pinned (the review planted `unaos/crates/.cargo/config.toml` and `kernel/.cargo/config`); Round 5 pins all eight, present or absent; a source replacement in `~/.cargo/config.toml` (outside the repo) is invisible to `cargo metadata` and named OPEN (it would also change every crate's bytes under the Cargo.lock checksums, which cargo refuses for crates.io sources) |
| a feature flag turning on an optional dependency | RED (Round 5: features from the kernel's own resolution, `cargo tree -p unaos-kernel`): the closure is resolved with `--all-features`, so every optional dependency is registered before any knob can arm it |
| vendored code pasted into an existing KERNEL file | PARTIAL: the KERNEL tripwire (max(200, 25 %)) forces a visible re-registration; the symbol wall catches it if it names an APP-DEBT crate; below the tripwire and naming no crate it is not seen (OPEN, named) |
| a git dependency | RED: any source but crates.io or an in-repo path is RED with no row form |
| a renamed package | RED: a dependency key that differs from its package is RED; rows key on package name and source, so a renamed directory is a new dependency |
| a new KERNEL file holding app code with no APP-DEBT crate use | OPEN (named): the file needs a row with a reason, which is a visible diff, but the gate cannot judge the reason |
| a re-export (`pub use <app crate>`) from a registered APP-DEBT file used by KERNEL files through the kernel's own path | PARTIAL: the symbol wall counts crate names, not types reached through `crate::video::vplay::…`; module-level calls from KERNEL files into APP-DEBT files are not counted (OPEN, named; a call walk like nonet-check.py's is the closing tool) |

## Classification (R142's reading: the burden is on KERNEL; unsure is APP-DEBT with the reason)

### Direct dependencies (47)

| dependency | class | why (one clause) | cite (first code use) | proposed ring-3 owner |
|---|---|---|---|---|
| `lazy_static` | KERNEL | lazily built kernel statics (the serial port, the IDT) | `kernel/src/pal.rs:18` | — |
| `spin` | KERNEL | the spin lock under crate::sync::Mutex and spin::Once | `kernel/src/hw.rs:610` | — |
| `volatile` | KERNEL | MMIO volatile wrapper; no use in kernel/src today (removal owed) | `unaos/crates/kernel/Cargo.toml (no use)` | — |
| `linked_list_allocator` | KERNEL | the kernel heap allocator | `kernel/src/allocator.rs:19` | — |
| `font8x8` | KERNEL | the 8x8 glyphs of the boot and panic console | `kernel/src/pal.rs:177` | — |
| `cfg-if` | KERNEL | the per-arch module switch | `kernel/src/arch/mod.rs:1` | — |
| `unaos-boot-info` | KERNEL | the loader-to-kernel boot record | `kernel/src/hw.rs:750` | — |
| `una-abi` | KERNEL | the ring-3 ABI (syscall numbers and wire layouts) | `kernel/src/aether.rs:271` | — |
| `midden_core` | APP-DEBT | the shell interpreter (verb table, parser) running in ring 0 | `kernel/src/aether.rs:381` | Midden (crates/user-midden, handlers/midden) |
| `jobs_core` | APP-DEBT | the jobs records core (Mica) behind a shell verb and Quarry | `kernel/src/fs/jobs.rs:101` | Mica (handlers/mica) |
| `exfat_core` | KERNEL | the exFAT reader the kernel mounts removable volumes with | `kernel/src/fs/exfat.rs:37` | — |
| `prefs_core` | APP-DEBT | the preference store schema; preferences are a service | `kernel/src/prefs.rs:75` | Principia (crates/user-prefs, handlers/principia) |
| `palette_core` | APP-DEBT | the desktop colour table (the look), not kernel business | `kernel/src/video/theme.rs:151` | a ring-3 desktop shell / window server (no CODEX handler named yet: Peter to name) |
| `trash_core` | APP-DEBT | the Trash rules; a file manager policy | `kernel/src/fs/trash.rs:24` | Matrix (handlers/matrix: Quarry, the file manager, as a ring-3 program) |
| `vein_core` | APP-DEBT | Vein prefs rules read by the Lumen witness | `kernel/src/lumen.rs:29` | Vein (crates/user-diag, handlers/vein) |
| `holocron_core` | APP-DEBT | the keyring core (seal, wipe); a key service | `kernel/src/keyring.rs:33` | Holocron (crates/user-holocron, handlers/holocron) |
| `wifi_core` | KERNEL | the 802.11 frame and firmware codec the Wi-Fi driver speaks | `kernel/src/wifi/assoc.rs:18` | — |
| `usbnet_core` | KERNEL | the USB Ethernet framing codec the usbnet driver speaks | `kernel/src/drivers/xhci/mod.rs:17307` | — |
| `probe_core` | APP-DEBT | unsure: Sonde probe sample decoding (IMU units) beside the HID driver | `kernel/src/sonde.rs:50` | Sonde (handlers/sonde) |
| `diag_core` | APP-DEBT | unsure: the self-diagnosis core whose program is crates/user-diag | `kernel/src/bootwit.rs:65` | Vein (crates/user-diag, handlers/vein) |
| `audio_core` | APP-DEBT | the audio decoders and resampler (Stria) | `kernel/src/soundopeners.rs:81` | Stria (crates/user-stria, handlers/stria) |
| `demux_core` | APP-DEBT | the video container demuxer (Stria) | `kernel/src/fs/attrfacts.rs:102` | Stria (crates/user-stria, handlers/stria) |
| `amber_core` | KERNEL | the GPT reader the kernel finds its root with | `kernel/src/arch/aarch64/sdmmc_tegra.rs:1093` | — |
| `elf_core` | KERNEL | the ELF reader the ring-3 loader maps programs with | `kernel/src/arch/aarch64/xwin.rs:585` | — |
| `type_core` | APP-DEBT | the MIME type table; typing files is a service | `kernel/src/fs/assoc.rs:43` | Matrix (handlers/matrix: Quarry, the file manager, as a ring-3 program) |
| `type_registry_core` | APP-DEBT | the type registry (which program opens what) | `kernel/src/fs/appres.rs:42` | Matrix (handlers/matrix: Quarry, the file manager, as a ring-3 program) |
| `ldso_core` | APP-DEBT | unsure: a dynamic loader run in ring 0 (ld.so is a ring-3 program) | `kernel/src/arch/x86_64/linuxabi/ldso.rs:30` | Aule (handlers/aule: the builder) |
| `crypto_core` | KERNEL | hashes and ciphers the kernel itself needs (boot digest, WPA, entropy) | `kernel/src/boot.rs:476` | — |
| `pixel_core` | APP-DEBT | the still-image decoders (PNG, JPEG, raw) and svg_core | `kernel/src/drivers/xhci/uvc.rs:639` | Facet (vessels/facet-view, handlers/facet) |
| `icc_core` | APP-DEBT | ICC colour transforms | `kernel/src/video/colour.rs:37` | Facet (vessels/facet-view, handlers/facet) |
| `font_core` | APP-DEBT | the outline font rasteriser and shaping beyond the boot console | `kernel/src/video/dpi.rs:60` | a ring-3 desktop shell / window server (no CODEX handler named yet: Peter to name) |
| `net` | KERNEL | the wire-format parsers of the network stack | `kernel/src/smolnet.rs:127` | — |
| `fdt` | KERNEL | the flattened device tree reader | `kernel/src/arch/aarch64/pci.rs:45` | — |
| `rast` | APP-DEBT | a software 3D rasteriser behind a demo | `kernel/src/rast_demo.rs:68` | Vug (crates/user-vug, vessels/vug-view) |
| `noto-sans-mono-bitmap` | KERNEL | the bitmap glyphs of the framebuffer console | `kernel/src/video/font.rs:110` | — |
| `vp8_core` | APP-DEBT | a video decoder (media player in ring 0) | `kernel/src/video/vplay.rs:154` | Stria (crates/user-stria, handlers/stria) |
| `av1_core` | APP-DEBT | a video decoder (media player in ring 0) | `kernel/src/video/player.rs:2002` | Stria (crates/user-stria, handlers/stria) |
| `yuv_core` | APP-DEBT | the media player colour conversion | `kernel/src/video/export.rs:530` | Stria (crates/user-stria, handlers/stria) |
| `timeline_core` | APP-DEBT | the editor timeline model (an editor in ring 0) | `kernel/src/video/export.rs:56` | Stria (crates/user-stria, handlers/stria) |
| `h264enc_core` | APP-DEBT | the editor export encoder | `kernel/src/video/export.rs:55` | Stria (crates/user-stria, handlers/stria) |
| `h264_core` | APP-DEBT | a video decoder used by the editor test | `kernel/src/video/player.rs:2173` | Stria (crates/user-stria, handlers/stria) |
| `unafs` | KERNEL | the native filesystem the kernel mounts as root | `kernel/src/keyring.rs:713` | — |
| `geode_core` | APP-DEBT | the .geode archive codec | `kernel/src/fs/geodew.rs:41` | Geode (handlers/geode) |
| `smoltcp` | KERNEL | the TCP/IP stack ring 3 sockets ride on | `kernel/src/net_phy.rs:50` | — |
| `unaos-xusb-fw` | KERNEL | the Tegra xHCI controller firmware blob (optional) | `kernel/src/arch/aarch64/xusb_tegra.rs:1499` | — |
| `x86_64` | KERNEL | x86 page tables, descriptors, port I/O | `kernel/src/lockowner.rs:48` | — |
| `uart_16550` | KERNEL | the x86 serial port driver | `kernel/src/arch/x86_64/serial.rs:19` | — |


Transitive (24 more packages, `via` rows): bit_field, bitflags (both), const_fn, rustversion, volatile 0.4 (x86_64); byteorder, heapless, hash32, stable_deref_trait, managed (smoltcp); lock_api, scopeguard, spin 0.9 (spin / lazy_static); spinning_top (linked_list_allocator); libm, thiserror, thiserror-impl, proc-macro2, quote, syn, unicode-ident (unafs, build-time for the last five); raw_core, svg_core (pixel_core: inherited debt, owner FACET).

Census of the seat's reading: 47 direct, 22 KERNEL, 25 APP-DEBT.

### APP-DEBT files (188 files, 209,480 of 626,543 lines; ceilings = today's counts; round 2 numbers)

| file (kernel/src/) | lines (ceiling) | owner | why |
|---|---|---|---|
| `aether.rs` | 461 | AETHER | Aether's ring-3 witness fixture |
| `arch/x86_64/linuxabi/ldso.rs` | 269 | AULE | unsure: the dynamic loader run in ring 0 |
| `arch/x86_64/linuxabi/selfbuild.rs` | 167 | AULE | unsure: self-build probes (compilers run as `tests` fixtures) |
| `arch/x86_64/linuxabi/selfbuild2.rs` | 158 | AULE | unsure: self-build probes (compilers run as `tests` fixtures) |
| `arch/x86_64/linuxabi/selfbuild3.rs` | 175 | AULE | unsure: self-build probes (compilers run as `tests` fixtures) |
| `arch/x86_64/linuxabi/selfbuild4.rs` | 238 | AULE | unsure: self-build probes (compilers run as `tests` fixtures) |
| `arch/x86_64/linuxabi/selfbuild5.rs` | 168 | AULE | unsure: self-build probes (compilers run as `tests` fixtures) |
| `arch/x86_64/linuxabi/selfbuild6.rs` | 199 | AULE | unsure: self-build probes (compilers run as `tests` fixtures) |
| `selfhost/extract.rs` | 1083 | AULE | the source-tree reader and extractor (tar, inflate) |
| `selfhost/inflate.rs` | 12 | AULE | the source-tree reader and extractor (tar, inflate) |
| `selfhost/mod.rs` | 436 | AULE | the source-tree reader and extractor (tar, inflate) |
| `selfhost/tar.rs` | 253 | AULE | the source-tree reader and extractor (tar, inflate) |
| `drivers/bt/avctp.rs` | 828 | COMSCAN | unsure: Bluetooth A2DP, AVRCP and SDP profiles (user space elsewhere) |
| `drivers/bt/avdtp.rs` | 1207 | COMSCAN | unsure: Bluetooth A2DP, AVRCP and SDP profiles (user space elsewhere) |
| `drivers/bt/sdp.rs` | 522 | COMSCAN | unsure: Bluetooth A2DP, AVRCP and SDP profiles (user space elsewhere) |
| `drivers/xhci/mtp.rs` | 1316 | COMSCAN | unsure: MTP and PTP camera protocols (user space elsewhere) |
| `drivers/xhci/ptp.rs` | 2155 | COMSCAN | unsure: MTP and PTP camera protocols (user space elsewhere) |
| `drivers/ehci/tpgest.rs` | 173 | DESKTOP | unsure: the trackpad gesture stage (input policy, Principia prefs) |
| `input/gestures.rs` | 331 | DESKTOP | unsure: the trackpad gesture recogniser (input policy) |
| `loginfurn.rs` | 214 | DESKTOP | the bare login |
| `splash.rs` | 1169 | DESKTOP | unsure: the boot splash |
| `ui.rs` | 280 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `ui_status.rs` | 1287 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/a11y.rs` | 333 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/a11yfilter.rs` | 287 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/appmenu.rs` | 347 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/appswitch.rs` | 470 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/bezel.rs` | 376 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/capture.rs` | 110 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/ceramic.rs` | 441 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/clipboard.rs` | 585 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/colour.rs` | 186 | DESKTOP | unsure: the display ICC transform (colour management) |
| `video/crystal.rs` | 2322 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/desktop.rs` | 4217 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/desktop_firmware.rs` | 675 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/desktopbuild.rs` | 743 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/dialog.rs` | 1431 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/dnd.rs` | 670 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/dock.rs` | 5393 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/dpi.rs` | 311 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/draw.rs` | 1368 | DESKTOP | unsure: the GUI drawing kit (a toolkit) |
| `video/filesearch.rs` | 599 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/keymap.rs` | 907 | DESKTOP | the desktop's key bindings |
| `video/knurl.rs` | 487 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/lag.rs` | 1574 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/launcher.rs` | 1079 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/lock.rs` | 547 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/login.rs` | 4195 | DESKTOP | the login screen |
| `video/loginrender.rs` | 340 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/loginwindow.rs` | 262 | DESKTOP | the login users list |
| `video/menubar.rs` | 4070 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/metrics.rs` | 445 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/motion.rs` | 351 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/notify.rs` | 1659 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/paper.rs` | 565 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/png.rs` | 8 | DESKTOP | the screenshot PNG encoder stub |
| `video/powerui.rs` | 203 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/prtscr.rs` | 2822 | DESKTOP | the screenshot tool |
| `video/rowstore.rs` | 158 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/shortcuts.rs` | 350 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/shotmask.rs` | 618 | DESKTOP | the screenshot tool |
| `video/shotsel.rs` | 482 | DESKTOP | the screenshot tool |
| `video/softy/chrome.rs` | 272 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/softy/mod.rs` | 177 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/softy/paint.rs` | 265 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/softy/palette.rs` | 362 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/softy/startmenu.rs` | 1052 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/softy/taskbar.rs` | 910 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/status.rs` | 1200 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/statusmenu.rs` | 449 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/strip.rs` | 2186 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/svclatch.rs` | 121 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/sysmenu.rs` | 373 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/text.rs` | 1607 | DESKTOP | unsure: UI text layout over font_core, beyond the boot console |
| `video/theme.rs` | 1195 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/toast.rs` | 226 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/veilcost.rs` | 161 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/wallpaper.rs` | 947 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/wincap.rs` | 260 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/winlist.rs` | 341 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/winmemory.rs` | 423 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/winmenu.rs` | 3385 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/winsnap.rs` | 545 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/wm.rs` | 34128 | DESKTOP | unsure: the window table and compositor; the device side is kernel, the window policy is a window server (split owed) |
| `video/zoom.rs` | 925 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `window2.rs` | 244 | DESKTOP | desktop furniture or window-server policy (an application face) |
| `video/facet.rs` | 2342 | FACET | the image viewer |
| `video/facet_anim.rs` | 522 | FACET | the image viewer |
| `video/facet_raw.rs` | 384 | FACET | the image viewer |
| `fs/geodew.rs` | 611 | GEODE | the .geode archive writer |
| `drivers/ehci/btkeyseal.rs` | 177 | HOLOCRON | unsure: the BT link-key seal (a keyring client) |
| `fs/holocron.rs` | 1836 | HOLOCRON | the keyring and its classed-record store |
| `fs/users.rs` | 4140 | HOLOCRON | unsure: the user records and the login session (a login service) |
| `keyring.rs` | 932 | HOLOCRON | the keyring and its classed-record store |
| `arch/aarch64/selfup_tegra.rs` | 599 | INSTALLER | unsure: the OS writing its own boot files (a self-updater) |
| `install/clone.rs` | 236 | INSTALLER | the installer engine and its windows |
| `install/fat32.rs` | 426 | INSTALLER | the installer engine and its windows |
| `install/gpt.rs` | 385 | INSTALLER | the installer engine and its windows |
| `install/mod.rs` | 761 | INSTALLER | the installer engine and its windows |
| `install/partition.rs` | 1702 | INSTALLER | the installer engine and its windows |
| `install/pi.rs` | 390 | INSTALLER | the installer engine and its windows |
| `install/selfguard.rs` | 705 | INSTALLER | the installer engine and its windows |
| `install/selfinstall.rs` | 1226 | INSTALLER | the installer engine and its windows |
| `install/unafsmirror.rs` | 166 | INSTALLER | the installer engine and its windows |
| `install/uninstall.rs` | 351 | INSTALLER | the installer engine and its windows |
| `video/install3.rs` | 812 | INSTALLER | the installer engine and its windows |
| `video/instgui.rs` | 1313 | INSTALLER | the installer engine and its windows |
| `lumen.rs` | 634 | LUMEN | Lumen's ring-3 witness fixture |
| `fs/appres.rs` | 874 | MATRIX | the program-resources registrar (icons and names for the dock and Quarry) |
| `fs/apptrust.rs` | 1104 | MATRIX | unsure: program trust for the registrar (which programs may open documents) |
| `fs/assoc.rs` | 1357 | MATRIX | the file-type registry and associations (which program opens what) |
| `fs/attrfacts.rs` | 478 | MATRIX | media facts sniffed into attributes (an indexer) |
| `fs/filetype.rs` | 532 | MATRIX | unsure: file typing by content sniffing with the media cores |
| `fs/ptpfs.rs` | 365 | MATRIX | unsure: a file view over a PTP camera (a user-space filesystem elsewhere) |
| `fs/search.rs` | 176 | MATRIX | unsure: find-files-by-name for the launcher and Quarry |
| `fs/trash.rs` | 479 | MATRIX | the Trash |
| `video/quarry.rs` | 106 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/attrcols.rs` | 546 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/columns.rs` | 1416 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/dragdrop.rs` | 742 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/folderview.rs` | 646 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/getinfo.rs` | 263 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/iconview.rs` | 229 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/live.rs` | 5588 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/livedir.rs` | 1483 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/millercols.rs` | 770 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/openers.rs` | 195 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/openwith.rs` | 162 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/ops.rs` | 1732 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/quicklook.rs` | 451 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/sidebar.rs` | 331 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/toolbar.rs` | 579 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `video/quarry/undo.rs` | 544 | MATRIX | Quarry, the file manager (R50 keeps it always running; it is an application) |
| `fs/jobs.rs` | 972 | MICA | the jobs records store |
| `execname.rs` | 86 | MIDDEN | the program-name note reader of the interpreter |
| `help.rs` | 322 | MIDDEN | the shell, its task, its line editor and its help |
| `help/index.rs` | 258 | MIDDEN | the shell, its task, its line editor and its help |
| `middenapp.rs` | 323 | MIDDEN | Midden's ring-3 witness fixture |
| `net_fetch.rs` | 106 | MIDDEN | the shell fetch verb (HTTP) |
| `pwwire.rs` | 182 | MIDDEN | unsure: the password redaction of the console wire (midden_core table) |
| `shell.rs` | 9073 | MIDDEN | the shell, its task, its line editor and its help |
| `shelltask.rs` | 604 | MIDDEN | the shell, its task, its line editor and its help |
| `shellux.rs` | 202 | MIDDEN | the shell, its task, its line editor and its help |
| `video/helpwin.rs` | 507 | MIDDEN | the shell, its task, its line editor and its help |
| `video/termsel.rs` | 1333 | MIDDEN | the terminal selection |
| `wifi/verb.rs` | 633 | MIDDEN | the shell wifi verb |
| `net_dns.rs` | 261 | NET | unsure: the DNS resolver |
| `clock/locale.rs` | 429 | PRINCIPIA | the locale and the time-zone table (owed B701 per its CHARTER) |
| `clock/tz.rs` | 194 | PRINCIPIA | the locale and the time-zone table (owed B701 per its CHARTER) |
| `install/abimage.rs` | 829 | PRINCIPIA | unsure: the A/B update slots (an updater) |
| `install/abslot.rs` | 217 | PRINCIPIA | unsure: the A/B update slots (an updater) |
| `prefchanged_fx.rs` | 104 | PRINCIPIA | the preference store and its client |
| `prefs.rs` | 2582 | PRINCIPIA | the preference store and its client |
| `prefs_client.rs` | 2342 | PRINCIPIA | the preference store and its client |
| `video/appearance.rs` | 180 | PRINCIPIA | the Settings window and its panes |
| `video/loginitems.rs` | 147 | PRINCIPIA | the Settings window and its panes |
| `video/look.rs` | 127 | PRINCIPIA | the Settings window and its panes |
| `video/notifypane.rs` | 319 | PRINCIPIA | the Settings window and its panes |
| `video/settings.rs` | 6581 | PRINCIPIA | the Settings window and its panes |
| `video/settingsfiles.rs` | 108 | PRINCIPIA | the Settings window and its panes |
| `video/activity.rs` | 535 | PULSE | the core-load window, the activity window and the perf HUD |
| `video/perfhud.rs` | 759 | PULSE | the core-load window, the activity window and the perf HUD |
| `video/pulsewin.rs` | 1001 | PULSE | the core-load window, the activity window and the perf HUD |
| `sonde.rs` | 847 | SONDE | unsure: Sonde's probe witness (`tests sonde`) |
| `audio/mixer.rs` | 1205 | STRIA | unsure: the sound mixer and resampler (a sound server) |
| `drivers/hda_play.rs` | 1907 | STRIA | a WAV player on the HDA stream |
| `drivers/xhci/uvc.rs` | 1172 | STRIA | unsure: the camera picture decoded (pixel_core JPEG) and shown in a window: a camera viewer |
| `soundopeners.rs` | 105 | STRIA | the sound opener routing (which program plays a file) |
| `striaapp.rs` | 177 | STRIA | Stria's ring-3 witness fixture |
| `video/export.rs` | 872 | STRIA | the editor's export (encode and mux) |
| `video/player.rs` | 2450 | STRIA | the A/V player window (an application face) |
| `video/vplay.rs` | 5392 | STRIA | the media player job and the timeline editor (an application in ring 0) |
| `unaapp.rs` | 679 | TABULA | UnaIDE's ring-3 witness fixture |
| `video/fileview.rs` | 615 | TABULA | the text viewer, text editor and rich text |
| `video/richtext.rs` | 297 | TABULA | the text viewer, text editor and rich text |
| `video/textedit.rs` | 767 | TABULA | the text viewer, text editor and rich text |
| `selftest.rs` | 1219 | TESTS | unsure: the test suite as a kernel command (holds app fixtures) |
| `smallfix3.rs` | 143 | TESTS | unsure: the test suite as a kernel command (holds app fixtures) |
| `smallfix4.rs` | 87 | TESTS | unsure: the test suite as a kernel command (holds app fixtures) |
| `smallfix5.rs` | 100 | TESTS | unsure: the test suite as a kernel command (holds app fixtures) |
| `smallfix6.rs` | 96 | TESTS | unsure: the test suite as a kernel command (holds app fixtures) |
| `smallfix7.rs` | 53 | TESTS | unsure: the test suite as a kernel command (holds app fixtures) |
| `tests.rs` | 8768 | TESTS | unsure: the test suite as a kernel command (holds app fixtures) |
| `tests_watch.rs` | 360 | TESTS | unsure: the test suite as a kernel command (holds app fixtures) |
| `selfdiag.rs` | 372 | VEIN | self-diagnosis (crates/user-diag is its ring-3 program) |
| `rast_demo.rs` | 1244 | VUG | a spinning-cube 3D demo |
| `net_sntp.rs` | 126 | ZIRCON | unsure: the SNTP time client |
| `net_sntp_client.rs` | 472 | ZIRCON | unsure: the SNTP time client |
| **total** | **209480** | | |


By owner (files, lines): DESKTOP 69 / 97,194 · MATRIX 25 / 21,148 · PRINCIPIA 13 / 14,159 · MIDDEN 12 / 13,629 · STRIA 8 / 13,280 · TESTS 8 / 10,826 · INSTALLER 13 / 9,072 · HOLOCRON 4 / 7,085 · COMSCAN 5 / 6,028 · FACET 3 / 3,248 · AULE 11 / 3,158 · TABULA 4 / 2,358 · PULSE 3 / 2,295 · VUG 1 / 1,244 · MICA 1 / 972 · SONDE 1 / 847 · LUMEN 1 / 634 · GEODE 1 / 611 · ZIRCON 2 / 598 · AETHER 1 / 461 · VEIN 1 / 372 · NET 1 / 261.

### KERNEL files (255), by rule (each registry row carries its own clause, from the file's header)

| rule | files | lines |
|---|---|---|
| explicit | 39 files | 51116 lines |
| arch/ | 59 files | 170651 lines |
| arch/x86_64/linuxabi/ | 14 files | 6683 lines |
| audio/ | 1 files | 837 lines |
| (root) | 38 files | 21264 lines |
| bus/ | 1 files | 125 lines |
| drivers/ | 59 files | 125916 lines |
| fs/ | 20 files | 25753 lines |
| input/ | 1 files | 486 lines |
| install/ | 1 files | 241 lines |
| wifi/ | 22 files | 13992 lines |

Explicit KERNEL rows (the compositor's device side, the console, IPC, the network stack): main.rs, lib.rs, allocator.rs, pipe.rs, bus.rs, bus_route.rs, netring3.rs, smolnet.rs, net_phy.rs, net_tick.rs, console.rs, termcolor.rs, termring.rs, pal.rs, user.rs, video/{mod, framebuffer, screen, blitter, beam, cursor, cursorshape, fbcon, font, panicscreen, witness, edidsrc, backlight, lidsleep, brightkeys, dimidle, desktop_uefi, wcf, wcg, wcpar, vperf, fbdirect, renderwedge}.rs, drivers/smart.rs.

### Crossings today (KERNEL file -> APP-DEBT crate, count of code mentions; ratchet down)

| KERNEL file | APP-DEBT crate | count |
|---|---|---|
| `arch/aarch64/syscall.rs` | `holocron_core` | 1 |
| `arch/aarch64/syscall.rs` | `midden_core` | 1 |
| `arch/x86_64/elf.rs` | `midden_core` | 5 |
| `arch/x86_64/syscall.rs` | `holocron_core` | 1 |
| `bootwit.rs` | `diag_core` | 6 |
| `drivers/dwi2c.rs` | `prefs_core` | 4 |
| `drivers/realsense_imu.rs` | `probe_core` | 2 |
| `drivers/uvc.rs` | `probe_core` | 1 |
| `fs/rootacl.rs` | `prefs_core` | 2 |
| `fs/unafs.rs` | `type_core` | 3 |
| `video/backlight.rs` | `prefs_core` | 4 |

### Outside includes today (rows)

tests.rs: `../../../arroyo`, `../../../scripts/k8-reach.registry`, `../../../builder/src/main.rs` (test fixture data, in an APP-DEBT file) · fs/appres.rs: `../../../../res/generic/generic.unares` (the generic app resources) · drivers/mt7925.rs, drivers/gpu/kepler_ucode.rs, wifi/firmware.rs: firmware `.pins` digests · arch/aarch64/syscall.rs: `concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/user_blob.bin")` (the ring-3 user blob, data the kernel loads into EL0).

## Consequence the seat names for Peter

With the burden on KERNEL, a third of the kernel's lines (shell.rs, tests.rs, wm.rs, the whole desktop furniture, Quarry, Settings, the installer) is APP-DEBT with a ceiling that may only go down: from this gate on, an arc that adds a shell verb, a test fixture or desktop furniture inside the kernel is RED until it lands in ring 3 or Peter rules the file kernel business (a `ruled:R<n>` reclassification). The `unsure` rows are where that ruling is cheapest.

## Round 2 — the measurer's FAIL (round 1) answered

Round 1: `MEASURE: FAIL — the transitive wall registers packages, not edges, and the symbol wall reads only
kernel/src`. Each point, and what the design now does (this section overrides the text above where they differ).

1. **Edges, not only packages (the FAIL).** Every package of the closure has a class: a `dep` row's class, or a
   `via` row's inherited class (the class of its `parent=`; `libm` is registered `parent=unafs` and is KERNEL,
   `svg_core`/`raw_core` are `parent=pixel_core` and are APP-DEBT). The gate walks every resolve-graph EDGE
   (non-dev) of the closure: an edge from a KERNEL package (the kernel crate itself excluded, its edges are the
   `dep` rows) to an APP-DEBT package is RED `KERNEL crate <p> depends on APP-DEBT <c>` unless an `edge <p> <c>
   ruled:R<n> -- reason` row exists; a new edge row needs a ruling other than R142. Today: zero such edges
   (measured: every KERNEL package's children are KERNEL).
2. **The scans run over every KERNEL path crate, not only kernel/src.** For each path package of class KERNEL
   (una-abi, boot-info, net, xusb-fw, exfat_core, wifi_core, usbnet_core, amber_core, elf_core, crypto_core,
   unafs): the include / `#[path]` scan (targets must stay inside that crate's directory, else the same rules
   as kernel/src), the symbol wall (an APP-DEBT crate name in its code is RED: no row form; the edge rule
   already forbids the dependency), and `build.rs`: a KERNEL path crate's `build.rs` is RED unless its `dep` row
   carries `build=yes` (today only `unaos-xusb-fw`, whose build script writes the optional bench firmware
   `include_bytes!` into OUT_DIR). The `lines=` tripwire counts every `.rs` under the crate dir.
3. **Non-literal includes.** `include!` whose argument is not a single string literal is RED with no row form,
   except `include!(concat!(env!("OUT_DIR"), …))` inside a crate whose `dep` row says `build=yes` (xusb-fw).
   `include_bytes!`/`include_str!` with a non-literal argument need an `include` row keyed by the argument's text
   (today one: the aarch64 user blob). `#[path]` is matched in both forms, `#[path = "…"]` and
   `#[cfg_attr(<pred>, path = "…")]`; a non-literal path is not Rust syntax.
4. **New direct dependency of EITHER class needs a ruling.** The seed freezes the direct dependency list of
   2026-12-14 (47 names). A `dep` row for a direct dependency not in the seed needs `ruled:R<n>` (not R142),
   KERNEL or APP-DEBT alike. `timeline_core` arrived as a new direct dependency; that is now Peter's word or RED.
5. **Per-file ceilings capped at the seed.** An APP-DEBT file row's `ceiling=` may never exceed its seed
   ceiling (and a crossing's `count=` its seed count). Shrinking shell.rs no longer buys vplay.rs room.
6. **KERNEL tripwire with an absolute cap.** A KERNEL file or KERNEL path crate is RED once it grows past
   `lines + max(200, min(lines/4, 300))` over its registered count: at most 300 lines of unregistered growth for
   any file (syscall.rs gets 300, not 6,600), and every re-registration is a visible `lines=` edit.
7. **Macros and aliases.** The symbol wall counts `#[macro_use]` on an `extern crate <c>` (a macro import),
   `extern crate <c> as <a>`, `use <c> as <a>` and `use <c>::{…} as …`; mentions of each alias count as the crate.
8. **Build-line flags.** The gate reads `unaos/crates/kernel/.cargo/config.toml` (today `[build] target`,
   `[unstable] build-std`, `rustflags = ["-C", "panic=abort"]`), `unaos/.cargo/config.toml` (one empty line),
   `<repo>/.cargo/config.toml` (`[build]` and a `runner`), and every line of `unaos/arroyo` and
   `unaos/builder/src/main.rs` that sets `RUSTFLAGS` (today `arroyo:127` `KERNEL_FP_RUSTFLAGS="-C panic=abort -C
   force-frame-pointers=yes"` and `builder/src/main.rs:354`). RED on `--extern`, `-L`, `-l`, `link-arg`,
   `[patch`, `[source`, `[replace`, `paths =` in any of them, and on `--config` carrying `patch` or `source` in a
   kernel cargo line.
9. **Named, not closed:** (a) content swapped inside an APP-DEBT file at an equal line count (dead code deleted,
   a new feature written in its place): line counts cannot see it; the ceiling still bounds the size. (b)
   `crates/bootloader` (UEFI, pre-kernel), `builder` (host), dev-dependencies (never linked): out of scope, the
   wall is ring 0's; the bootloader is a candidate for its own wall. (c) `~/.cargo/config.toml` source
   replacement (outside the repo). (d) a new KERNEL file holding app code that names no APP-DEBT crate, under
   the file wall's reason line. (e) calls from KERNEL files into APP-DEBT kernel modules (`crate::video::vplay::…`)
   and re-exports through them: the crate-name wall does not trace module paths; a call walk (nonet-check.py's
   walker) is the closing tool, owed.
10. **Classification re-read row by row.** Every KERNEL file row now carries its own clause built from the file's
   own header line, read for each of the 255 files; the re-read moved four files to APP-DEBT:
   `drivers/xhci/uvc.rs` (the camera picture decoded with pixel_core and shown in a window: a viewer; owner STRIA),
   `fs/apptrust.rs` (registrar policy; MATRIX), `drivers/ehci/tpgest.rs` (gesture stage, Principia prefs;
   DESKTOP), `arch/aarch64/selfup_tegra.rs` (the OS writing its own boot files: an updater; INSTALLER), all
   `unsure`. Now 188 APP-DEBT files, 209,480 lines; 255 KERNEL files; 11 crossings (the uvc and tpgest ones
   left with their files). `drivers/uvc.rs` (UVC descriptor census and PROBE: a class driver) and
   `drivers/usb/uac.rs` (USB audio class transport) stay KERNEL; `drivers/uvc.rs`'s `probe_core` use is a crossing.
11. **ALIGN corrections.** ALIGN 4 was wrong about `.cargo`: `unaos/.cargo/config.toml` is one empty line, the
   repo root's `.cargo/config.toml` has `[build]` and a `runner`, and the kernel's own
   `unaos/crates/kernel/.cargo/config.toml` sets the target, `build-std` and `rustflags` (item 8 reads all three).
   `unaos/crates/kernel/Cargo.lock` exists beside the manifest; the workspace build uses `unaos/Cargo.lock`
   (the kernel is a member), so the gate reads the closure from `cargo metadata` at `unaos/`, never from either
   lock file. `arroyo:15302` (not :15301) is the `check_both` call.
12. **Real-parser fixtures.** The self-test adds an on-disk fixture tree under the gate's TMPDIR: a fixture
   kernel manifest with a `[patch.crates-io]` table and a `build = "b.rs"` key, a fixture config with `--extern`
   in rustflags, and a metadata JSON fixture with a git source and a KERNEL->APP-DEBT edge, each read by the
   SAME parsing functions the real run uses; each must be RED naming its token.

Updated census of the seat's reading: 47 direct (22 KERNEL, 25 APP-DEBT), 24 via, 0 KERNEL->APP-DEBT edges,
443 files (255 KERNEL, 188 APP-DEBT, 209,480 APP-DEBT lines), 11 crossings, 8 outside includes.

## Round 3 — the measurer's FAIL (round 2) answered: the kernel build lines

Round 2: `MEASURE: FAIL — Round 2 item 8 (build-line flags) is factually wrong`: `unaos/arroyo` has 29
`RUSTFLAGS=` lines, most of them ring-3 builds; the kernel is built from several `cd "$WORKSPACE_DIR/crates/kernel"`
blocks, one of them (kernel8, :12913-12916) with `RUSTFLAGS="-C link-arg=-T…/pi-baremetal.ld"`; the target-spec
JSONs can carry link arguments. Item 8 is REPLACED by this:

1. **Kernel build sites, found by shape, counted.** A kernel build site is (a) in `unaos/arroyo`, a line
   `cd "$WORKSPACE_DIR/crates/kernel"` and the lines after it up to the next `cd "$WORKSPACE_DIR"` (or 40 lines,
   or a line that is only `}`), and (b) in `unaos/builder/src/main.rs`, the command chain from a
   `.current_dir(workspace_dir.join("crates/kernel"))` up to the statement's `;`. Today: arroyo 6 sites (:3749
   x86 build, :4832 and :4843 aarch64 build, :8864 the cfg-leg workers whose cargo line is in `_cfg_slot_worker`
   (:8769), :9271 the blob-gate check, :12913 kernel8) and builder 1 (:344-354). The registry carries
   `buildsites arroyo=6 builder=1`; a site added or removed is RED `kernel build sites changed`. (The cfg-leg
   worker's cargo line is outside the cd block; `_cfg_slot_worker`'s body is read as a seventh arroyo block by
   name.)
2. **Every flag on those sites is registered by value.** In each site the gate collects the flag-bearing tokens:
   `RUSTFLAGS=<value>` / `.env("RUSTFLAGS", <value>)`, `--target <value>`, `--config <value>`, `-Z <value>`,
   `--extern …`, `-L …`, `-l …`, `link-arg…`, `CARGO_ENCODED_RUSTFLAGS`, `RUSTC_WRAPPER`, `RUSTC=`. Each distinct
   token must be a `buildflag "<token as written>" -- reason` row (today: `RUSTFLAGS="$KERNEL_FP_RUSTFLAGS"`,
   `RUSTFLAGS="-C link-arg=-T${WORKSPACE_DIR}/crates/kernel/pi-baremetal.ld"`, the builder's
   `"-C panic=abort -C force-frame-pointers=yes"`, `--target ../../x86_64-unaos.json`,
   `--target ../../aarch64-unaos.json`, `--target ../../aarch64-base.json`, `--target "$_ftgt"`, the builder's
   `"../../x86_64-unaos.json"`, `-Z json-target-spec`); an unregistered token is RED naming it. `--extern`,
   `-L`, `-l`, `RUSTC_WRAPPER`, `RUSTC=` and any `link-arg` other than the registered `-T…pi-baremetal.ld` have
   no row form. The variables those tokens expand are pinned by value: the `KERNEL_FP_RUSTFLAGS=` and
   `NIGHTLY_FLAGS=` definition lines (`arroyo:121`, `:127`) must equal their `buildvar` rows.
3. **Target specs pinned.** Every `unaos/*.json` target spec (today five: aarch64-base, aarch64-unaos,
   x86_64-base, x86_64-unaos, x86_64-unknown-none) has its link-bearing keys pinned in a `targetspec <file>
   <canonical json of the keys>` row: `linker`, `linker-flavor`, `pre-link-args`, `post-link-args`,
   `late-link-args`, `late-link-args-dynamic`, `late-link-args-static`, `pre-link-objects`, `post-link-objects`,
   `pre-link-objects-fallback`, `post-link-objects-fallback`, `link-script`, `link-self-contained`. Today the only
   link argument is `pre-link-args: --fix-cortex-a53-843419` on both aarch64 specs. A change or a new spec is RED.
   The kernel crate's `unaos/crates/kernel/.cargo/config.toml` `rustflags` and `[build] target` are pinned the
   same way (`kconfig` row; today `["-C", "panic=abort"]`, `../../x86_64-unaos.json`).
4. **Self-test fixtures** for (1)-(3): a fixture arroyo text with a seventh kernel site; a fixture site with
   `RUSTFLAGS="-C link-arg=/x/editor.o"`; a fixture with `--extern tl=…`; a fixture target spec with
   `post-link-objects`; each RED naming its token, read by the same extraction functions as the real run.
5. **The three smaller round-2 points.** (a) `build.rs` is checked on EVERY path crate of the closure, KERNEL and
   APP-DEBT alike: a build script in any of them needs `build=yes` on its row (today only `unaos-xusb-fw`).
   (b) An APP-DEBT path crate (timeline_core, pixel_core, …) has no size ceiling because ring 3 legitimately
   grows it; what reaches ring 0 from it through an existing APP-DEBT kernel file at an equal line count is
   NAMED OPEN under Round 2 item 9(a); the per-file ceilings and the seed still bound the kernel side.
   (c) A `via` package's class is computed, not copied: KERNEL if any KERNEL package in the closure depends on it,
   otherwise APP-DEBT; the row's `parent=` must be a real parent and is only its provenance (libm: KERNEL,
   reached from unafs).

## Round 4 (written, NOT yet measured) — the round-3 FAIL answered

Round 3: `MEASURE: FAIL — Round 3 checks build flags only inside each kernel build site's text, but cargo also
takes flags from the environment and from config keys the gate doesn't pin`. The measurer said it would PASS with
(a)-(c) and the site-finder widening below. The three-round limit was reached; no code was written. The next
session measures this section once, then builds.

1. **Build environment.** The gate scans all of `unaos/arroyo`, `unaos/builder/src/main.rs` and every
   `unaos/scripts/*.sh` for assignments and `export`s of RUSTFLAGS, CARGO_ENCODED_RUSTFLAGS, CARGO_BUILD_*,
   CARGO_TARGET_*_{RUSTFLAGS,LINKER,RUNNER}, RUSTC, RUSTC_WRAPPER, RUSTC_WORKSPACE_WRAPPER, RUSTDOCFLAGS (and the
   builder's `.env(<one of those>, …)`). One that is not inside a registered kernel build site and not a
   `buildenv <file> "<line as written>"` row is RED. A non-exported `VAR=… cargo …` prefix on a line that is not a
   kernel site (the ring-3 builds) is not this gate's. Today's rows: `export RUSTUP_TOOLCHAIN` (arroyo:15178) and
   `export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER` (arroyo:15248), each registered with its reason (a
   toolchain pin; a ring-3 musl linker, not a kernel target). The developer's own shell environment is NAMED
   OPEN, like `~/.cargo`.
2. **The three `.cargo/config.toml` files pinned whole** (`unaos/crates/kernel/.cargo/config.toml`,
   `unaos/.cargo/config.toml`, `<repo>/.cargo/config.toml`): a `cargoconfig <path> sha256=<hex>` row each; any
   byte change is RED `cargo config changed`, with the new digest printed for a deliberate re-registration.
3. **Site finder widened.** Besides the `cd "$WORKSPACE_DIR/crates/kernel"` blocks, `_cfg_slot_worker` and the
   builder's `current_dir(...crates/kernel)` chain, any non-comment line in `unaos/arroyo` or `unaos/scripts/*.sh`
   that runs cargo and names `crates/kernel`, `unaos-kernel` or `-p unaos-kernel` (a `--manifest-path`, a
   subshell `cd`) is a kernel site and counts against `buildsites`. Measured by the measurer: no script file has
   such a line today (the hits in foldleg.sh, banner-cert.sh, twoboot.sh, test-roots.sh, check-roots.sh,
   knob-hygiene.sh are comments or strings). `--target "$_ftgt"` (the cfg-leg feed) is registered as a
   `cargo check`-only token: it builds no image.
4. **Self-test fixtures added:** a top-level `export RUSTFLAGS="-C link-arg=/x/editor.o"`, an
   `export CARGO_TARGET_AARCH64_UNAOS_LINKER=/x/wrap.sh`, a `rustc-wrapper` line in the kernel's config, a
   `--manifest-path …/crates/kernel/Cargo.toml` cargo line in a fixture script; each RED naming its token.
5. **Features: the closure is the kernel's own feature set, and dependency features are pinned** (coordinator,
   2026-12-14: the cloud seat adds `audio_core` to `timeline_core` as an OPTIONAL dependency under a feature
   `render` the kernel leaves off). `--all-features` on `cargo metadata` turns on every feature of the
   WORKSPACE MEMBERS only, i.e. every kernel knob in `[features]` (the union of every image any knob can build);
   the shared cores are outside the workspace (`exclude = ["libs"]`), so their own optional features are on only
   when a kernel feature or a dependency asks for them. Measured: in the `--all-features` resolve `timeline_core`
   has features `[]` (its `std` is off), `midden_core` `[installdemo, login, uvc]` (std off), `pixel_core`
   `[default, svg]`. So `timeline_core/render` and its `audio_core` edge are NOT in the closure while no kernel
   feature enables them. Per target, the edge's `dep_kinds[].target` cfg (`target_arch = "x86_64"` /
   `"aarch64"`) attributes each edge to its arch; the walls hold the union. To make "enabling it later" RED:
   every closure package's row carries `features=<sorted list>` (the resolve node's features); a package whose
   resolved feature list differs from its row is RED `features changed: <pkg> +<added> -<removed>`, and an added
   feature on an APP-DEBT package needs a ruling other than R142. Self-test fixture: a metadata fixture where
   `timeline_core` gains `render` and an `audio_core` edge, RED naming `render`.

## Build (2026-12-14) — what changed from Round 4

The coordinator ruled Round 4 the design of record with no fourth measure, and gave the build rulings: structural walls
hard red from day one; STRIA (vplay.rs, player.rs, export.rs, striaapp.rs, hda_play.rs, soundopeners.rs and its eight
crates) hard, no raise row; every other owner a per-file and per-group ceiling at the seed, growth red unless a `raise`
row names the file, the new ceiling, a resolving ledger id and what was fixed, printed under DEBT GREW, red under
STRICT; seed at 99a98dab6. A second correction: the classification is the seat's call by a stated rule, not Peter's
to mark. Every `unsure` row above was resolved by that rule (reasons in `seedtool/classes.py` and the registry):
audio/mixer.rs moved to a new owner SOUND (a sound server), drivers/xhci/uvc.rs to CAMERA (a camera viewer), fs/ptpfs.rs
to COMSCAN, install/abimage.rs and abslot.rs to INSTALLER; all stay APP-DEBT, the mixed ones with the split named.
The measurement corrected one claim of this design: two `#[path]` modules DO reach outside `kernel/src`
(drivers/bt/avdtp.rs -> libs/media/sbc_core/src/sbc.rs; install/abimage.rs -> crates/bootloader/src/kelfsha.rs).
They are seeded `include … code=yes lines=` rows; a third is red. Build-script content of in-repo crates
(xusb-fw's build.rs) is pinned by sha256, and xusb-fw's OUT_DIR `include!` is the one non-literal include allowed.

## Round 5 (2026-12-14) — the seat's decisions on the independent review (REVIEW: FAIL)

The review of 99a98dab6..244c4c553 planted bypasses (`kernelwall-review/kw/bypass.py`); fourteen came back GREEN. These
are the seat's decisions, built as written; the review is the measure and its reviewer re-reads.

1. **Unit.** Every ceiling, tripwire, crate size and include size is the byte count of the comment-stripped,
   whitespace-stripped text (string contents kept), not a newline count: the tree folds code onto existing lines
   (1,381 LINE-NEUTRAL / FOLDED markers). Re-seeded in that unit at 99a98dab6. (case A)
2. **Classification.** arch/x86_64/syscall.rs, arch/aarch64/syscall.rs, main.rs, arch/aarch64/display_tegra.rs and
   video/fnrow.rs are APP-DEBT (the first four mixed); install/abslot.rs is KERNEL (the boot path). No path-prefix
   default: every KERNEL file's reason is its own. Mechanical re-judge: a KERNEL file naming an APP-DEBT kernel module or
   crate is mixed (APP-DEBT, split owed), unless every mention is a hand-off — a mention of a MIXED file, whose kernel
   half the split keeps (syscall, main, wm, users, the TESTS files, mixer, xhci/uvc, tpgest, colour, pwwire,
   display_tegra, and every file this rule moves). Owner: the group the file names most. 94 files moved.
3. **Call wall and KERNEL growth.** (a) Each KERNEL file's count of mentions of APP-DEBT modules and crates (and of
   aliases an APP-DEBT file re-exports with `pub use <crate> as <alias>`) is seeded and only goes down; a rise is RED with
   no row form. (case D) (b) A KERNEL row whose `size=` or `mods=` is above its seed, or a KERNEL row not in the seed,
   needs `ledger=<id>` resolving to a ledger row that names the file. (cases B, J) The silent headroom stays, in bytes:
   max(1024, min(size/4, 8192)). A new `mod` (inline or not) in a KERNEL file is a `mods=` rise. (cases C, N)
   The mentions in (a) are of app code: pure APP-DEBT modules, APP-DEBT crates and their re-exported aliases. A
   mention of a file seeded MIXED is a hand-off (the rule of item 2) and is counted apart as `handoffs=`: seeded, and a
   rise is a registration naming a ledger row that names the file, as for `size=`. Reason: the mention rule makes the
   kernel lock (sync.rs), the block layer, video/mod.rs and 110 other files mixed, and 91 KERNEL files name them; held
   with no row form, no driver could take a new lock. The hole this leaves (a ledger-named hand-off may reach the app
   half of a mixed file) is in the header.
4. **Citations.** A `ruled:` row cites a RULINGS row whose text names its subject (file path or crate name; seeded rows
   may name SR10264, which R142's row does). A `raise` row's ledger row names the file or crate. A new APP-DEBT file is
   RED without a ruling naming it, whatever headroom was freed. (cases G, G2)
5. **Closure.** A `via` row not in the seed whose class is APP-DEBT needs a ruling naming the crate. (case E) Every
   APP-DEBT path crate the kernel links has a size ratchet with a `raise crate:<name>` row form (ledger row names the
   crate) — except the eight Stria crates, which ring-3 Stria must be free to grow: for those the kernel's resolved
   features and the set of their items named from kernel files are seeded and may not grow, with no row form.
   (case M) Growth inside a function the kernel already calls stays a hole, said in the header.
6. **Configs and flags.** `.cargo/config` and `.cargo/config.toml` are pinned in every directory from crates/kernel up
   to the repo root, present or absent (eight pins). (case F) Kernel cargo commands are tokenised (env prefixes, every
   word, `-C` values and everything after `--`); link-arg / link-args / --extern / -L / -l / wrappers / linkers are
   RED with no row form (the Pi linker script excepted). A `$VAR` on a kernel cargo command not in the seed is RED with
   no row form; the seed holds the ones there today. (cases H, I)
7. **Walk.** A symlink under kernel/src or inside a linked path crate is RED; `target` is skipped only at a crate
   root; include and `#[path]` targets resolve with realpath. (case O)
8. **Features.** From `cargo tree -p unaos-kernel --all-features --target all -e normal,build --offline` (the kernel's
   own resolution: 0.1 s offline), not the workspace-unified metadata. syn, for one, resolves without `full` for the
   kernel alone.
9. **Plants.** Every RED line carries a tag unique to its check (`RED [tag] …`); every tag has a plant that asserts on
   it, and the self-test fails if a tag has none. Live controls on the real tree: edges seen, manifest tables parsed,
   directories walked and build sites found must be above their floors, so a zero finding is not a broken pattern. The
   two walls that expect zero findings on the tree (`edge`: no KERNEL crate depends on an APP-DEBT crate; `crate.names`:
   no KERNEL path crate names one) print how much they looked at and give NO VERDICT under 10 edges / 10 files. The arroyo
   plant adds an editor call to a REGISTERED KERNEL file (allocator.rs).
12. **Docs.** The run discipline cites R107 and R113. The LOCKTYPE comment is back on its own `_gates_one` row.

## Round 6 (2026-12-14) — the seat's decisions on the re-review of 17d5c5475 (REVIEW: FAIL)

The re-review (`kernelwall-review/kw2/bypass2.py`, a fixture with a 42 KB KERNEL driver and a large mixed file) found the
owner's own case green: editor code in a non-Stria file. These are the seat's decisions, built as written.

1. **Mixed files are under the call wall.** Each MIXED file's count of mentions of pure-app modules, APP-DEBT crates
   and re-exported aliases is seeded (`mentions=` on its row) and only goes down, with no row form. A raise row pays
   only for growth that names no new app code. (S3, V, U red; S2, a scheduler fix under a raise, green.)
2. **Hand-offs are held by item, not by count.** `handoffs=` is gone. Every item a KERNEL file names in a MIXED file
   has an `mitem <file>::<item>` row: `kernel` with a reason, or `app` with its owner. A KERNEL or MIXED file naming
   an `app` item beyond the seeded (file, item) pairs is RED with no row form; naming an item that has no row is RED
   until a row classifies it. Items named at the seed only by MIXED files carry no row; their seeded (file, item)
   pairs stand, and a new pair needs a row. A new `kernel` item row prints in the merge review block. Child modules
   and `self` are not items (they are module mentions). A seeded `app` item reclassified `kernel` cites a ruling
   naming it.
3. **Mentions by token.** In KERNEL and MIXED files the leaf name of every pure-app module (`vplay`, `dock`, …) is
   counted as a code token wherever it stands (a path, a use, a macro argument), seeded on the row (`tokens=`) and
   only going down. A token that cannot name a module is not counted: after `.`, before `(`, `!` or a single `:`, a
   declared name (`let x`, `fn x`, …), or `P::leaf` where `P::leaf` is a module that is not app code. A `use` glob or
   alias whose target is an APP-DEBT module or an ancestor of one (`use crate::video as vv`, `use crate::video::*`,
   `use super::*` where the parent holds app code) is RED unless seeded as it stands (50 at the seed, among them the
   `use super::*` lines). In every non-Stria file, mentions of a Stria crate only go down (seeded per file).
4. **The ledger valve.** A cited ledger row must name the subject as a whole path token
   (`(?<![\w/.])subject(?![\w])`, the kernel-relative path or the full repo path; a crate by its name), so `main.rs`
   inside `builder/src/main.rs` does not match. A ledger id in the set frozen at the seed (its list and sha256 are seed
   rows) is refused. Every raise row, every KERNEL registration above or outside the seed, and every new `kernel` item
   row prints in a MERGE REVIEW block, green or red, for the independent reviewer to read each.
5. **KERNEL file size.** A shrink is RED until `size=` is lowered. The silent headroom is headroom(SEED size) and
   never re-arms: rowless growth is allowed only up to min(registered, seed) + headroom(seed); a registration above
   the seed (by a ledger row) grants none; a file not in the seed has none. Deleted bytes are not refilled past that.
   What the gate cannot see is said plainly: self-contained app logic naming no app code, inside the headroom or
   under a ledger row; the second case prints in the review block, the first in nothing.
6. **Plants** for alias, glob, macro argument, superstring ledger match, seed-era ledger id, shrink then refill,
   headroom re-arm, a mixed file naming new app code under a raise, a KERNEL call to an app item, an unclassified item.
   The control that certified silent growth is now a limit plant at headroom(seed)+1. The fixture's driver is ~40 KB
   and its mixed scheduler file ~60 KB.
7. **Docs** say only what the gate does. Holes named: an equal-size swap inside a pure-app file; method calls on an
   already-named Stria type; the values of the seeded `$VAR`s; a second crates.io version of a registered crate;
   crates/bootloader, builder and dev-dependencies; and self-contained app logic in a KERNEL file (item 5).
8. **Reported, not fixed:** the MIXED files that are mixed for one mention (see the hand-back and README).

Measured at the seed before building: 254 distinct items of MIXED files are named by KERNEL files (these get rows);
1,544 by KERNEL and MIXED files together (the 1,290 named only from MIXED files are held by their seeded pairs, not by
rows — classifying them by hand is the split's work); 50 wide uses; 3,910 leaf tokens in 169 files.

**Round 6, as built (one change from item 5 above).** Lowering `size=` with no row would let a file shrink, lower its
size=, then raise size= back toward the seed with no ledger row, spending its deleted bytes in two commits. So the
silent headroom exists only while `size=` is the seed size (limit seed + headroom(seed)); any `size=` off the seed,
lowered or raised, is the exact limit and carries a ledger row (not frozen, naming the file), which prints in the merge
review block. The rest of the section stands as written. The frozen ledger set is every ledger id at base 99a98dab6
(3,552) plus SR10264, the gate's own row written on this branch. Items: 254 rows, 242 kernel and 12 app
(`seedtool/kitems.py`).

## Round 7 (2026-12-14) — closing the conditions of the review of 158d7f122 (REVIEW: PASS WITH CONDITIONS)

The seat's decisions, built as written; the last round.

1. **`{self as v}`.** A use tree's trailing `self` is its parent: `use crate::video::{self as v}` is the alias
   `crate::video as v`, so it is a wide use (RED, no row form), and `v::wm::w1()` cannot reach an app item unseen. A
   plant carries the reviewer's repro on the KERNEL driver.
2. **Leaf tokens by position only.** A pure-app leaf counts where it can name a module: in path position (`leaf ::` or
   `:: leaf`, `r#leaf` included), inside a `use` tree, or as an argument of a macro defined in the same file that takes
   an `$x:ident` or `$x:path` fragment. A local binding, a field, a format argument or any other bare word never counts.
   Plants keep T (alias), T2 (glob), T4 (macro argument), T6 (`r#vplay`), V (a mixed file names vplay) and D (an
   alias re-exported through vplay) red. The reviewer's 30-commit replay runs once on a copy pointed at this gate.
3. **Size.** KERNEL: lowering `size=` needs no row; the lowered value is the exact limit (no headroom), so a shrink
   then a refill is red. A `size=` above min(seed, the merge-base registry's size=) needs a ledger row. The silent
   headroom, headroom(seed), exists only while `size=` is the seed size. MIXED files take the same rule on `ceiling=`:
   growth up to headroom(seed) with no row while the ceiling is the seed ceiling (STRIA files stay hard); the call wall
   on them is unchanged.
4. **Fresh ledger ids; review against the merge base.** A ledger id may be cited by one registry row only; a second
   citation is red (`ledger.reused`). The MERGE REVIEW block prints only the growth rows that differ from the registry
   at the merge base: `git merge-base HEAD <ref>` with `<ref>` = `$UNAOS_KERNELWALL_BASE`, else `main`; when there is
   no merge base, or the registry did not exist there, the base is the seed (every off-seed row prints) and the block
   says so. The same base registry supplies the "registered" size of item 3.
5. **Two items reclassified app.** `console.rs::Console` (the shell session, history, line editor and window chrome)
   and aarch64 `syscall.rs::user_input_enqueue` (key routing to strip, quarry and focus policy) are app, owner DESKTOP;
   the other aarch64 `syscall.rs` items carry a reason each. The README's run-time line is corrected (the gate took
   2 min 28 s with its self-test; 0.1 s is the `cargo tree` call alone), and it says the gate has no mode that skips the
   self-test.
6. **Repair rows (seat decision).** A bug fix to app code already in a MIXED file must be able to land. One row form:
   `repair <file> mentions=+N tokens=+N ledger=<id> -- <what was repaired>`. It raises that file's mention and token
   allowance over the seed by N, only for names the file already mentioned at the seed (the seed lists each MIXED
   file's names: `mname <file> <name>`); it cites a fresh ledger id (not frozen, naming the file, cited by no other row)
   and always prints in MERGE REVIEW. A repair row on a KERNEL file, or a repair that admits a name the file did not
   mention at the seed, is red. Plants: a repair on a KERNEL file, a repair introducing a new app module, a repair
   whose id another row cites.

## Round 8 (2026-12-14) — the last round: the conditions of the review of 81b8cf243

Written after the gate commit 9bbe06cb8 (the order of Rounds 6 and 7 — note first — was not kept this round); the
decisions are the coordinator's C1–C7, built as written:

- **C1.** Every `macro_rules!` of the crate whose body puts a fragment of any type (tt included) in path position
  (`$x ::`, `:: $x`, `$($p)* ::`; `$crate` is not a fragment) is collected across all crate files; a pure-app leaf in
  the arguments of any invocation of such a macro, in any file, is a token. The real tree has 0 such macros today.
- **C2.** In KERNEL and MIXED files an alias or glob of an APP-DEBT crate, a `pub use` of one (each brace entry), and
  `extern crate X as Y` of one are wide uses: red unless seeded as they stand (3 new ones seeded, all non-pub aliases).
- **C3.** Seed plus the file's repair rows must equal the registered mentions= / tokens= (`repair.unused`).
- **C4.** A registry row whose text changed from the merge base may not cite a ledger id a merge-base row cites.
- **C5.** Base ref `$UNAOS_KERNELWALL_BASE`, default `main`; a missing ref or no merge base is NO VERDICT; the seed is
  the base only when the merge base has no registry (it predates the gate) or the tree is not a git work tree's top
  (fixtures and harness copies); the MERGE REVIEW header names the base.
- **C6.** A `#[path]` or `cfg_attr(.., path)` whose target is an APP-DEBT file is red unless seeded (`pathapp`, 40 at
  the seed); a #[path] module's path is the declaring file's module plus the DECLARED name. Nested #[path] chains are
  resolved one level (the declaring file's own path, not its #[path] alias).
- **C7.** The README's holes list carries what stays open.
