# VFS: the unifying virtual-filesystem layer

Status: **VFS-1 (adoption) landed** — the shell's path verbs now RESOLVE THROUGH THE MOUNT TABLE.
This closes the gap the spine left open: VFS-1 built the resolver but marked itself "unconsumed —
shell/syscall adoption is follow-up", and §4 named that follow-up outright ("wiring the shell … onto
it is the follow-up adoption arc"). Until now the Pi ran **three disjoint path universes** — `ls`
resolved against native UnaFS with a hand-rolled `/usb` prefix branch, `cat` (and the other
FAT-direct verbs) resolved `/` as the SD FAT root, and only `run`/`bg`/`mount` used the table. The
same typed path meant three different files depending on which verb read it. See §12.

On top of:

**VFS-3** — the USB FAT stick is in the VFS namespace at `/usb`, alongside the SD boot FAT at
`/boot` and the native UnaFS root at `/` (see §11). The `FatBackend` is parametrized by its block
source, so ONE `MountTable` reaches both FAT volumes at once; the USB mount is bound only when the
stick is present. On top of:

**VFS-2** — the write surface is implemented for both backends
(`unaos/crates/kernel/src/fs/vfs.rs`), on top of VFS-1's read/resolve/authorize spine.
> **RELICS (R26, 2026-09-06).** The verb was `vfs` until Peter's ruling replaced the house
> names with the standard ones; it is now `mount`, which also answers the volume table
> (`mount` with no arguments) and the FAT geometry the retired `fatinfo` printed. The MODULE
> is still `fs/vfs.rs` and every `vfs_*` helper keeps its name — a module is not a verb.
> On aarch64 the plain mutating verbs (`touch`/`write`/`append`/`mkdir`/`rm`/`mv`) now resolve
> through this same namespace, which is what let the `u*` family retire.

First consumer landed (**SHELL-WRITE**): the panel shell's `mount` verb
(`unaos/crates/kernel/src/shell.rs`) routes create / write / truncate / unlink
through the `MountTable` over one namespace — the native UnaFS volume at `/`, the
FAT boot partition at `/boot`. `mount write|append|rm|mkdir <path> [text]`, writing as
`KERNEL_PRINCIPAL` (the shell's trusted-operator posture). `SYS_OPEN` and the
`genet`/net paths remain follow-up adoptions. VFS-2's write path is also proven by
two self-verifying on-card witnesses (§9).

## 1. Why a VFS, and why now

Three filesystems now coexist on one machine:

* the **native UnaFS** volume (journaled, per-object ACL, the kernel's attribute home);
* the **on-SD FAT** volume (the boot/data card);
* a **hot-plugged USB FAT** stick (metal-proven on the Jetson install path).

Until now each was reached by an ad-hoc call at the use site — `fat::mount()` here,
`unafs::with_unafs()` there — and the namespace split (`/` versus `/usb`) was hand-rolled
inside the shell. That does not scale to a ring-3 line where EL0 programs open files by name
and must not know or care which volume backs a path. The VFS replaces the ad-hoc dispatch with
**one namespace**: a mount table maps a path prefix to a backend, a resolver splits a path into
`(backend, volume-relative path)`, and every backend answers the same small read-side trait.

This is forced work, not speculative: FAT + UnaFS + USB-FAT already coexist, and the installer
line (which stages from the USB stick onto the native volume) needs a single `open("/…")` that
does not branch on volume at every call site.

## 2. Not POSIX — the right shape for UnaOS

We deliberately do **not** reproduce the POSIX inode/dentry VFS. UnaOS owns the whole stack, so
the trait is exactly the surface an open-for-read needs today, plus the one thing that makes a
capability OS different from Unix: **the ACL check is part of the open contract, not a bolt-on.**

The backend trait (`VfsBackend`):

```
fn volume_name(&self) -> &str;
fn read_dir(&self, rel: &str) -> Result<Vec<DirEnt>, VfsError>;
fn stat(&self, rel: &str) -> Result<Stat, VfsError>;
fn read(&self, rel: &str, offset: u64, len: usize) -> Result<Vec<u8>, VfsError>;
fn authorize_read(&self, rel: &str, principal: &str) -> Result<(), VfsError>;
fn open_read(&self, rel: &str, principal: &str) -> Result<Stat, VfsError> { /* authorize, then stat */ }
```

`rel` is always **volume-relative** — the resolver has already stripped the mount prefix. `""`
or `"/"` is the volume root. The default `open_read` fixes the open ordering for every backend:
**authorize first, then stat**, so a denied principal never learns even a file's size or that a
name is a file. Backends do not override that ordering.

**Write (VFS-2) — the mutating half.** VFS-2 lands the write surface the `&self` receivers left
room for, honoring the op naming this section shaped — `create` / `write` / `unlink`, plus
`truncate`:

```
fn authorize_write(&self, rel: &str, principal: &str) -> Result<(), VfsError>;
fn create(&self, rel: &str, kind: NodeKind, principal: &str) -> Result<Stat, VfsError>;
fn write(&self, rel: &str, offset: u64, data: &[u8], principal: &str) -> Result<usize, VfsError>;
fn truncate(&self, rel: &str, size: u64, principal: &str) -> Result<(), VfsError>;
fn unlink(&self, rel: &str, principal: &str) -> Result<(), VfsError>;
```

Every mutating verb composes the **write** ACL check first (`authorize_write`, the mutating twin
of `authorize_read`), then acts — the same authorize-first discipline as `open_read`. The trait's
default bodies return `VfsError::Unsupported`, so the surface is **opt-in**: a read-only backend
(or the witness mock) inherits "no mutation" for every verb unchanged.

The two backends already carried rich write paths (FAT in-place/grow/create, UnaFS journaled CoW);
VFS-2 is thin plumbing onto them, not a rewrite. See §5.3 (write authorization) and §8.1 (the
per-backend implementation and its bounds).

## 3. Path resolution contract

### 3.1 Mount-prefix resolution (VFS-owned)

The mount table resolves an absolute path by **longest matching prefix**, matching only at a
path-component boundary:

* `/` (the root mount) claims everything; the relative remainder is the whole path.
* A named prefix such as `/usb` claims `/usb` (remainder `""`, the mount point itself) and
  `/usb/a/b` (remainder `/a/b`) — but **never** `/usbfoo` (no boundary; that stays on the root
  volume). This boundary rule is a witnessed assertion (§7).
* Prefixes are canonicalized on mount: a leading `/` is ensured and a trailing `/` (other than
  the bare root) is dropped, so `usb`, `/usb`, and `/usb/` name one mount.

### 3.2 Component resolution (backend-owned)

Case and long-name posture belong to the **backend**, not the VFS. The VFS forwards `rel`
verbatim; each backend applies its own on-disk rule:

| Backend      | Case posture              | Long names                        |
| ------------ | ------------------------- | --------------------------------- |
| FAT          | case-**insensitive**      | VFAT LFN, else 8.3 short name     |
| native UnaFS | case-**sensitive**, exact-byte | native names (no 8.3 folding) |

This matches each medium's truth (FAT stores short names uppercased; UnaFS stores names
verbatim) and keeps the VFS from imposing a normalization neither backend wants. A consumer that
wants case-folding across a heterogeneous namespace layers it above the VFS, not inside it.

## 4. The namespace of record

**The names now have their own file: [`layout.md`](layout.md)** (LAYOUT, orin 18). This section
owns the *shape*; that file owns the *names*, per platform, as measured — plus what was
deliberately not created, and the open questions.

The live boot-time mount set:

```
/          → the native root  (UnaFS on the Pi; the card's FAT on the Orin and on x86)
/boot      → the volume this machine booted from
/apps      → the programs on that volume  (= /boot's APPS/ directory, a `FatBackend::rooted` mount)
/usb       → FAT              (hot-plugged stick; volume-level ACL)
```

This is the "do it right" shape: the **native** filesystem is the root of the namespace, and
foreign (FAT) volumes hang off named mount points. It generalizes the metal-proven `/` vs `/usb`
split the shell hand-rolled — any future volume becomes an additional named mount (`/net/…`)
without new dispatch code. VFSROUTE (§13) wired the shell onto it; `SYS_OPEN` is **not** wired
onto it and remains a flat 8.3 volume-root namespace, which is why the EL0 fixture blobs stay in
the root ([`layout.md`](layout.md) §2.1, §5.2).

## 5. How the ACL check composes across native and foreign volumes

This is the load-bearing design ruling, because the two backends have **fundamentally different
ownership models** and `SYS_OPEN` must present one authorization story.

### 5.1 Native UnaFS — per-object ACL (unchanged)

The native backend defers `authorize_read` to `unafs::read_authz` — the **same** owner/grants
evaluator the syscall layer's live-read check already uses (§`04_SECURITY_IMMUNITY/permission_model.md`
U6). Semantics are unchanged: kernel authority permits; a public object (no `owner`) permits; the
owner permits; a `grants:<principal>` row permits **iff** it carries the READ right (`CAP_READ`);
a deleted live object fails closed for everyone. The VFS adds no policy here — it routes to the
one evaluator so a VFS open and a direct `SYS_OPEN` authorize identically.

### 5.2 Foreign volumes (FAT) — the volume-level capability ruling

**FAT has no owners.** Rather than fabricate per-file owners for a format that does not carry
them, a foreign volume is authorized **at mount time**:

* the mount entry carries a single **volume principal** (the principal that mounted it — the
  installer for the boot stick, `kernel` by default) and an optional **world-readable** posture;
* **every object on the volume inherits that one posture** — there are no per-file grants;
* `authorize_read` on a foreign volume permits the volume principal, kernel authority always, and
  everyone iff the mount is world-readable; else `Denied`.

**Consequences, documented deliberately:**

* **Revocation granularity for a foreign volume is the unmount**, not a per-file grant. Ejecting
  (or programmatically unmounting) `/usb` is the revocation of every capability that volume
  conferred — cleanly, because after unmount the prefix no longer resolves to that backend
  (§7 asserts this).
* A foreign volume cannot express "file A private, file B shared" — that expressiveness is a
  property of the **native** ACL, and is a concrete reason the installer copies foreign content
  onto the native volume (where it acquires a real owner) rather than serving it in place.
* The mounting caller chooses the posture from the trust it has in the medium: the boot stick is
  mounted world-readable (its contents are the install image, meant to be read); a user's data
  stick would be mounted with a private volume principal.

This keeps the VFS **policy-honest**: it never invents ownership metadata a medium does not carry,
and it never silently widens the native ACL to accommodate a foreign one.

### 5.3 Write authorization (VFS-2)

The write ACL mirrors the read ACL's split, testing the **write** right rather than the read
right:

* **Native (per-object).** `authorize_write` consults the same per-object `owner`/`grants:<principal>`
  attributes, admitting the owner, a `grants` row that carries the **write** right (`CAP_WRITE`,
  decoded by the ONE `rights_from_native` decoder the syscall grant machinery uses), kernel
  authority, and a public object (no `owner` — a public native object is writable as it is
  readable). A GONE inode fails closed for everyone (deletion is total revocation). `create`
  authorizes against the **parent directory's** write right (the leaf does not exist yet); the
  other verbs authorize against the target.
* **Foreign (FAT, volume-level).** Only the volume principal and kernel authority may write.
  The **world-readable** posture does **not** confer write — a stick mounted for reading is not
  thereby writable; a world-*writable* mount would be a separate future flag.
  One exception (SR10502): a plugged removable disk bound to the signed-in person is writable by
  that person's own programs, where their desktop may write it. Fixed disks are not.

A newly `create`d **native** object acquires the creating principal as its `owner`, so it is not
left world-writable — the "acquires a real owner" property §5.2 names as the reason the installer
copies foreign content onto the native volume. Kernel-created native objects stay public (no
owner row).

## 6. Hot-mount / unmount lifecycle

The mount table is the lifecycle surface:

* `mount(prefix, backend)` binds a volume at a prefix — at boot for the native root and the SD
  FAT, and **at hot-plug time** for a USB stick (the Jetson install path proves the need: a stick
  appears after boot and must enter the namespace without a reboot). Re-mounting a live prefix
  replaces its backend (a swapped card).
* `unmount(prefix)` removes a mount on eject. For a foreign volume this is also its authorization
  teardown (§5.2). The spine's `unmount` is synchronous set-removal; **quiescing in-flight opens
  before an unmount** (a descriptor still referencing an ejected volume) is an adoption-arc
  concern — the read-only spine holds no descriptors, so there is nothing to quiesce yet.

The backend adapters are **stateless** with respect to the medium: the FAT adapter re-mounts
through `fat::mount()` per call and the native adapter flows through the one coherent
`unafs::with_unafs()` mount, so a swapped or remounted volume is observed on the next access —
the same posture the shell's existing FAT commands already rely on.

## 7. The VFS-1 witness

`vfs::vfs1_resolution_witness()` is an arch-neutral, disk-free unit-shaped proof. Two in-RAM mock
backends stand in for a native and a foreign volume, mounted at `/` and `/usb`, and the witness
asserts:

1. **routing** — `/usb/b.txt` → the usb backend with remainder `/b.txt`; `/a.txt` → the native
   backend with remainder `/a.txt`; `/usb` (the mount point) → usb with an empty remainder;
2. **boundary** — `/usbfoo` stays on the root volume (does not leak into `/usb`);
3. **read** composes across both backends;
4. **ACL** — the native posture permits the owner and kernel, denies a stranger; the foreign
   posture permits the volume principal and kernel, denies a non-volume principal;
5. **unmount is revocation** — after `unmount("/usb")`, `/usb/b.txt` no longer resolves to the
   usb backend (it falls through to the root volume).

The function returns `Ok(())` when every assertion holds and `Err(reason)` naming the first that
fails. It is a pure function compiled on both arches (proving the spine is arch-neutral); a
follow-up arc may wire it behind the `witness` feature alongside the other kernel selftests.

## 8. Backend write implementation (VFS-2) and its bounds

Both adapters plumb the trait's write verbs onto the backends' existing, already-crash-safe
mutation primitives — no new on-disk mutation logic is introduced.

**FAT (`FatBackend`).** `create` → `create_in_dir` (file) / `create_dir` (directory);
`write` → `write_grow` (which subsumes overwrite-in-place, append-at-EOF, and free-cluster
allocation from the FAT, publishing the grown `size`/`first_cluster` to the directory entry
LAST — data and both FATs durable first); `unlink` → `delete_located` (marks the directory slot
`0xE5` FIRST, then frees the chain). `truncate` supports grow (zero-extend via `write_grow`),
no-op, and truncate-**to-zero** (`delete_located` + a fresh 0-length entry — the only shrink the
public FAT surface expresses).

**Native (`NativeBackend`).** `create` → `create_file` / `mkdir` then a per-object `owner`
attribute (§5.3); `write` → `write_data` (journaled CoW); `unlink` → `unlink`. `truncate`
supports grow and no-op.

**Documented bounds (this arc):**

* ~~**FAT LFN write is out of scope.** `create` accepts only representable 8.3 short names
  (`format_83`); a non-representable name is `VfsError::Unsupported`.~~ **CLOSED by FATLFN
  (2026-09-22) — see §16.** `create` now accepts any legal VFAT long name and writes the component
  run; only a name `lfn_units` refuses (a control byte, one of `" * / : < > ? \ |`, a leading or
  trailing space, a trailing dot, or past 255 UTF-16 units) is still `VfsError::Unsupported`. The
  backend needed no change at all: `FatBackend::create` calls `create_in_dir` (`vfs.rs:1321`,
  `:1372`), and that is the function FATLFN taught to route.
* **No non-zero in-place shrink.** `0 < size < current` is `VfsError::Unsupported` on both
  backends — neither carries an in-place shrink primitive. For **native**, even shrink-to-zero is
  `Unsupported`: doing it by unlink+recreate would DROP the per-object ACL, the one thing the
  native volume must never silently lose. (FAT truncate-to-zero is fine — FAT has no per-object
  ACL to preserve.) A caller wanting smaller content creates a fresh object and writes it.
* **`offset > size` (a sparse hole) is rejected**, matching `write_grow`'s no-hole contract.

**Failure safety.** Every write is write-through and each backend step is atomic under its own
lock, so a mid-sequence failure leaves the volume consistent, never partial-committed: a failed
FAT grow keeps the OLD (smaller) size (size is published last); a failed native mutation unwinds
to the last committed root (CoW). The witnesses (§9) abort with a `FAIL` line rather than commit a
half-write.

### 8.1 VFSX86 — `FatBackend` is arch-neutral (2026-08-21)

From VFS-1/VFS-2 until this change, `impl VfsBackend for FatBackend` — and its helpers
`read_only`, `resolve_entry`, `resolve_parent`, `fat_err`, `fat_create_err` — were
`#[cfg(target_arch = "aarch64")]`. On x86_64 `FatBackend` was therefore a struct with no backend
impl: it could not be coerced to `Box<dyn VfsBackend>`, so it could not be mounted into a
`MountTable` at all, and every x86 consumer that needed to write a file routed around the VFS and
called `fs::fat`'s directory primitives directly.

**The gate had no hardware reason.** It recorded where the work was done — the Pi came first — not
a property of the code. The impl body contains no arch-specific line, and every primitive it calls
is compiled unconditionally on x86_64 and always was: `fat::mount_source` (whose own `match` even
carries an x86-only `Sdhc` arm), `read_root` / `read_dir` / `read_at`, and the entire write half
(`locate_in_dir`, `create_in_dir`, `create_dir`, `write_grow`, `delete_located`). The single
genuinely gated dependency was `fat::fat_reason`, itself gated only by its first caller (the Pi's
USB mount witness) despite being a total `match` over a plain enum; it is now arch-neutral too.

The gate is therefore **removed**, and the VFS is a real seam on both chips. `NativeBackend` keeps
its gate, which does have a stated reason: the kernel `unafs` module is itself aarch64-only.

**What this does NOT do.** Widening the seam does not enroll anyone in the x86 write discipline.
x86 has no in-`fat.rs` FAT/directory mutation lock — `with_fat_lock` / `with_dir_lock` are
`#[inline(always)]` passthroughs there, and volume consistency is held caller-side by the **X86
FAT-MUTATOR ROSTER** documented on `fat::with_fat_lock`. This impl is a seam, not a caller: as
landed it has **zero x86 callers**, so it mutates nothing and joins no roster row. The roster rule
binds whoever calls it — an x86 consumer migrating onto these verbs must either submit through the
storage-service task or run in program order on the BSP main loop ahead of the launchers, and must
add itself to that roster.

**Consumer migration is deliberately not part of this change.** The three existing direct callers
(`shell.rs`, `flight_recorder.rs`, and the Holocron bond store) still call `fs::fat` directly. What
they gain by migrating is the half of the check they do not reproduce today: each write verb calls
`authorize_write` FIRST, which refuses a read-only volume (`Unsupported`, via `FatBackend::read_only`
→ `BlockSource::write_veto`) and *then* enforces the volume-principal ACL (`principal ==
self.principal || principal == KERNEL_PRINCIPAL`; the `world_readable` posture is deliberately not
consulted for writes). The direct callers reproduce the read-only refusal and **not** the ACL.

Known blockers a migration arc must clear first (none of which this change is blocked on):

* **No x86 mount registration exists.** Every `MountTable` in the tree is built per-call, and every
  registration site is aarch64-gated. x86 has no mount table to present a principal to yet.
* **`FatBackend`'s source is fixed by its constructor** (`new` → `Default`, `new_usb` → `Usb`).
  There is no constructor for `mount_program_source()` / `BlockSource::Sdhc`, which is what
  `shell.rs` actually resolves to on x86.
* **Missing verbs.** The trait has no `remove_dir` / `rename_entry` / `move_entry`, so the shell's
  `rmdir`, `mv`, and recursive-copy tree half cannot migrate without extending it.
* **`flight_recorder::write_log` is roster row 2 precisely because it is NOT a mutator** (bounded
  `write_at` over an already-reserved chain, writing no FAT entry and no directory sector). Routing
  it through `VfsBackend::write` (→ `write_grow`) would convert it into a directory-sector RMW on
  the unsynchronized x86 path — a regression against the roster, not a refactor. It also needs a
  `first_cluster` back from reservation, which `create`/`truncate` do not surface.
* **Holocron's write must stay deferred past the `EHCI_HID` lock.** The Bluetooth bonding chain
  that produces the record runs under `drivers::ehci::EHCI_HID`, inside which a store call must be
  a memcpy and nothing else; a FAT write there would contend the xHCI storage loan from inside the
  EHCI service pass and hold keyboard and trackpad hostage for its duration. The deferral is a
  `flush_if_dirty` guard *above* `write_store_file`, so swapping in `MountTable` calls does not by
  itself break it — but the check sits per-call-site rather than on the seam. A migration arc should
  decide whether a "no driver lock held" assertion belongs on the trait's write verbs.

**Verification status — the runtime proof is owed at metal.** This change is gated on
`./arroyo check` (green, both arches, all 12 cfg-gated legs including `x86-all` and the seven x86
feature mixes) plus the static call-path trace below. It carries **no QEMU or hardware run**: the
witnesses that would drive it (`vfs2_fat_write_witness`) are invoked only from
`arch/aarch64/syscall.rs`, so an x86 runtime proof needs a call site in `arch/x86_64/syscall.rs` —
outside the VFS lane. Landing the seam unconsumed is what makes that acceptable: nothing executes
this code on x86 until a consumer or a witness is wired to it, and wiring either is a separate arc
that must bring its own runtime evidence.

The static path an x86 `VfsBackend::write` takes to the medium, and where the two checks sit:

| Step | Location |
|---|---|
| `FatBackend::write` — calls `authorize_write` FIRST | `fs/vfs.rs:712` |
| `authorize_write` — **read-only refusal** (`VfsError::Unsupported`) | `fs/vfs.rs:664` → `read_only` `fs/vfs.rs:479` → `BlockSource::write_veto` `fs/fat.rs:648` |
| `authorize_write` — **principal ACL** (`VfsError::Denied`) | `fs/vfs.rs:664` |
| mount the volume from the backend's source | `fat::mount_source` `fs/fat.rs:1509` |
| resolve parent dir, locate the leaf | `resolve_parent` `fs/vfs.rs:524` → `locate_in_dir` `fs/fat.rs:3029` |
| grow/overwrite, publishing size LAST | `write_grow` `fs/fat.rs:2910` |
| data write → sector run | `write_span` `fs/fat.rs:2623` → `wr_sector` / `wr_sectors` `fs/fat.rs:1887` / `1902` |
| extent-checked dispatch to the block layer | `write_sector` `fs/fat.rs:736` |
| the medium | `block::write_block` (Default) / **`block::write_block_usb`** (Usb) / `block::write_block_sdhc` (x86+`sdhcblk`) — `fs/fat.rs:746` / `747` / `751` |

**Metal watch item — the lines a future boot must show.** When a consumer or an x86 witness is
wired to this seam, that arc must produce, on an x86 boot with a writable FAT volume:

1. a create → write → read-back → checksum round-trip through a `MountTable`, i.e. the
   `:: VFS2: write test — created <path>, wrote <n>, readback OK :: PASS ::` line §9 defines, with
   the scratch file unlinked afterwards; and
2. the **refusal** arm on the same boot: a write attempted against a volume whose `write_veto()` is
   `Some` must return `VfsError::Unsupported` **before** any sector is touched, and a write
   presenting a principal that is neither the volume principal nor `KERNEL_PRINCIPAL` must return
   `VfsError::Denied`. A green round-trip without both refusals is not the proof.

## 9. The VFS-2 write witnesses

Two on-card, self-cleaning witnesses prove a `create` → `write` → read-back → checksum round-trip
through the mount table to each real backend (aarch64-only; honest skip when the volume is absent).
Since VFSX86 (§8.1) the *FAT backend* is arch-neutral, so `vfs2_fat_write_witness`'s aarch64-only
reach is now a property of its **call site** (`arch/aarch64/syscall.rs`), not of `FatBackend`; an
x86 equivalent needs a call site in `arch/x86_64/syscall.rs`, which is outside the VFS lane.
`vfs2_native_write_witness` stays aarch64-only for the backend reason (`unafs` is aarch64-gated):

* `vfs::vfs2_fat_write_witness()` — FAT volume mounted at `/`;
* `vfs::vfs2_native_write_witness()` — native UnaFS volume mounted at `/`.

Each emits `:: VFS2: write test — created <path>, wrote <n>, readback OK :: PASS ::` and unlinks
its scratch file. They are invoked from the `syscall.rs` storage battery (after the K-series, so
their scratch never perturbs those fixtures); because `syscall.rs` is outside the VFS lane, that
one-line-per-witness wiring lands as a deferred diff alongside this arc.

## 11. VFS-3 — the USB volume in the namespace

VFS-2's SHELL-WRITE consumer flagged a gap: the `FatBackend` always mounted through
`fat::mount()` (the globally-registered block device = the SD boot partition on the Pi), so the
hot-plugged USB stick — the volume `ls /usb` and the `/fs/usb` HTTP route already read through
`fat::mount_source(BlockSource::Usb)` — could not be reached through the `MountTable` at all. The
namespace of record (§4) names `/usb → FAT`, but nothing could bind it.

**The fix (the VFS-1 design intent, made real).** `FatBackend` now carries the
`fat::BlockSource` it mounts through, and `MountTable` can therefore hold BOTH FAT volumes at
once, each reaching its own device:

```
/          → native UnaFS   (BlockSource::Default via unafs; per-object ACL)
/boot       → FAT boot part   (BlockSource::Default; the SD card; writable)
/usb       → FAT USB stick   (BlockSource::Usb; the xHCI stick; READ-ONLY)
```

* `FatBackend::new(volume, principal, world_readable)` mounts the `Default` source (the boot
  FAT), unchanged — every VFS-2 call site keeps working.
* `FatBackend::new_usb(volume, principal)` mounts the `Usb` source (world-readable), the same
  read-only xHCI mount `ls /usb` uses.

**Read-only is honored honestly, not fabricated as writable.** The `Usb` block source is
**read-only by construction** (PIUSB-27: `write_sector` refuses any non-`Default` source, so no
FAT/dir/data write can ever reach the stick). The adapter mirrors that guard at the VFS layer:
`authorize_write` refuses every write verb on a non-`Default` source with `VfsError::Unsupported`
(`-ENOTSUP`, a clean "read-only volume" answer) BEFORE it touches the block path — never a raw
I/O error, and never by weakening the block-layer guard. A future world-*writable* USB flag (or a
USB WRITE(10) path) is the only thing that would relax this; VFS-3 does not, and must not, invent
one. Writing a USB stick's contents onto a writable volume is the installer's copy-onto-native
job (§5.2), not an in-place `/usb` write.

**Honest hot-plug (doc §6).** The `/usb` mount is bound only when the stick is actually
enumerated *and its FAT is mountable* — `vfs_mount_table()` (one table, rebuilt when a volume changes: `fs/mountcache.rs`, SR10302)
and the witness both do a `mount_source(Usb)` presence check at build time. Absent (or the medium
unreadable) → `/usb` is simply not in the table. A stick plugged (or ejected) between commands is
picked up on the next `mount`. See §11.2 for how a mutating verb reports an unbound `/usb`.

**The shell `mount` verb picks it up automatically.** `vfs_mount_table()` gained the conditional
`/usb` mount, so `mount write|append|rm|mkdir /usb/...` route through the same four verbs — read
paths work, writes return `-ENOTSUP` (the read-only posture). No new dispatch code.

### 11.1 The VFS-3 USB-mount witness

`vfs::vfs3_usb_mount_witness()` (aarch64) builds a `MountTable` with `/boot` (Default) and `/usb`
(Usb) and proves through the table that the USB volume is reachable (its root lists, a file reads
back), that the read-only guard is enforced (a `create` at `/usb/...` returns `Unsupported`, no
panic), and that `/boot` coexists (its root still lists) — emitting
`:: VFS3: usb-mount test — /usb root <n> entries, read <m> bytes, read-only enforced, /boot coexists=<b> :: PASS ::`.

This is a **metal** proof, honest-skip under QEMU: the stick is reached through the xHCI `Usb`
source, which needs the BCM2711 PCIe RC + VL805 xHCI. QEMU raspi4b models no PCIe RC and attaches
no usb-storage, so `mount_source(Usb)` finds no device and the witness prints
`:: VFS3: usb-mount — no USB volume — skipped ::` there (verified under
`UNAOS_V3D=1 UNAOS_GENET=1 UNAOS_PIUSB=1 ./arroyo kernel8-test`). The positive PASS line is the
attended-metal evidence — the same posture the whole piusb line carries ("attended-metal for
positive verify"). Its permanent call site is the aarch64 storage/USB path (co-located with
`piusb27_service`, where the stick is live), which lives outside the VFS lane; that one-line
wiring lands as a deferred diff, and a temporary proof captured the QEMU skip line for this arc
(reverted after capture), exactly as VFS-2 did.

### 11.2 VFS-4 — unbound `/usb` reports "volume not mounted", not `-ENOENT`

The P44 metal sitting exposed a **misdirecting error message**. With the USB stick fully
enumerated (`storage enumerated … 30436 MiB`), `mount write /usb/test123.txt hi` returned
`mount write: /usb/test123.txt: no such file or directory (-ENOENT)`. Root cause was **upstream of
the VFS** (PIUSB-34): the stick's `READ(10)` of LBA 0 returned all-zeros with a *passing* CSW, so
`fat::mount_source(Usb)` honestly found no FAT volume, and `vfs_mount_table()`'s presence check
therefore never bound `/usb`. The path then fell through the longest-prefix resolver to the native
root (`/` claims everything), where `NativeBackend::create` tried to resolve the parent `/usb` as a
*native* path, failed, and surfaced `-ENOENT` — as if the file were missing, when in truth the
whole **volume** was not mounted. That misdirection cost bench time.

VFS-4 fixes the reporting half (the block-layer read fault is PIUSB-34's lane). The shell reserves
the volume prefixes that may be absent (`RESERVED_VOLUME_PREFIXES = ["/usb", "/boot"]`), and
`vfs_cmd` checks — before dispatch, for *every* verb — whether the target path names a reserved
volume that is not in the live mount table (`unmounted_reserved_volume`, boundary-matched exactly
as the resolver: `/usb` and `/usb/…` match, `/usbfoo` does not). If so it reports
`mount <op>: <path>: volume /usb not mounted (-ENODEV)` and stops, instead of letting the path fall
through to the native root. The honest-absent posture of §6 is preserved — an unbound `/usb` is
still simply not in the table — but the *message* now names the real condition. `/` is deliberately
excluded from the reserved set: it is always mounted and is the legitimate fall-through for
un-prefixed paths. No new dispatch code beyond the one guard; when `/usb` *is* bound (the FAT
mounts), every verb routes to `FatBackend` exactly as before.

The FAT root-level create walk itself was exonerated: `vfs2_fat_write_witness` already proves a
`create → write → read-back` round-trip on a FAT volume root through the same `MountTable` /
`FatBackend` path (it runs green in the aarch64 storage battery), so no `(b)`-type create-walk bug
exists — the only defect was the presence/reporting path above.

## 10. File map

* `unaos/crates/kernel/src/fs/vfs.rs` — the spine + adapters: `VfsError`, `NodeKind`, `Stat`,
  `DirEnt`, the `VfsBackend` trait (read + write surface), `MountTable` (mount/unmount/resolve +
  read/write resolve-then-dispatch conveniences), the `FatBackend` and `NativeBackend` adapters
  (read + write), the VFS-1 resolution witness, the two VFS-2 write witnesses, and the VFS-1
  adoption routing witness (`vfs1_routing_witness`).
* `unaos/crates/kernel/src/shell.rs` — the routing seam (§12): `vfs_path` (the one
  argument -> absolute-path entry), `vfs_mount_table`, `vfs_ls_collect` + `pi_ls` (the single
  listing collector and renderer), `vfs_cat`, `vfs_mtime_field`, `vfs_err`,
  `unmounted_reserved_volume`, and `read_el0_image`/`vfs_cmd` as seam consumers.
* `unaos/crates/kernel/src/fs/fat.rs`, `…/unafs.rs` — the backends the adapters wrap (unchanged
  by VFS-2; their existing write primitives are consumed as-is).

## 12. VFS-1 (adoption) — the routing seam

VFS-1 through VFS-4 built a correct mount table and then used it in three places. The verbs an
operator actually types mostly did not go through it, so the namespace the docs described was not
the namespace the shell implemented.

### 12.1 What was actually wrong

Three path universes coexisted on aarch64:

1. **FAT-direct + cwd** — `cat`, `stat`, `cp`, `mv`, `rm`, `head`, `tail`, `find`, `du`, `hexdump`, `cd`
   and friends bound `fat::mount_program_source()` and treated `/` as the **SD FAT root**.
2. **unafs + an inline `/usb` branch** — `ls` alone, resolving against **native UnaFS**, with a
   hand-rolled `if path == "/usb" || path.starts_with("/usb/")` test choosing a second, duplicate
   listing renderer.
3. **the `MountTable`** — `run`, `bg`, `mount`, where `/`, `/boot` and `/usb` meant what §4 says.

Consequences: `ls /boot` failed (no `/boot` branch existed in `ls`); `cat /usb/FILE` failed (the name
resolved as a literal FAT directory called `usb`); `cat /X` and `ls /X` named **different files**;
and `run`/`bg`/`mount` ignored the cwd entirely, so a relative name after a `cd` resolved against the
root. The `/usb` prefix test was also the exact `starts_with` bug §3.1's boundary rule exists to
prevent — it was correct only because it was hand-checked, not because it used the resolver.

### 12.2 The seam

One function, `shell::vfs_path(arg)`, turns an operator-typed argument into an absolute VFS path
(`normalize_path` against the cwd — purely lexical, so `.` collapses and `..` pops before any
backend is consulted). Every routed verb calls it and nothing else. **Which volume the path lands
on is then decided solely by `MountTable::resolve`'s longest-prefix rule — never by the verb.**

Adopted this arc: `ls`/`dir` (via the new `vfs_ls_collect`), `cat`/`type`, `run`, `bg`, `mount`. All
five now agree on `/` = native UnaFS, `/boot` = SD boot FAT, `/usb` = the stick.

Two per-volume listing collectors (`pi_ls_collect` against unafs, `pi_usb_ls_collect` against the
USB FAT) and their two renderers collapsed into one collector and one renderer — the duplication
existed *only* to serve the prefix branch. `ls /` also stopped probing `usb_info()` for its `usb/`
pseudo-row: mount points immediately below the listed path are now synthesized **from the mount
table**, so `/boot` appears the same way `/usb` does, and an absent stick contributes no row (the
honest hot-plug posture of §6, unchanged).

Two guards that existed on one verb became shared rather than re-derived:

* the VFS-4 `-ENODEV` guard (a path naming a reserved-but-unbound volume reports the *volume* as
  missing, not a bare `-ENOENT` off the native root) now covers `ls`, `cat`, `run` and `bg` as well
  as `mount`. `run /usb/X` with the stick absent previously reproduced the exact P44 misdirection
  VFS-4 fixed for `mount`;
* the cwd, which the mount-table verbs did not honour at all.

### 12.3 `DirEnt` gained `size` and `mtime`

`ls` could not be routed through the table while `DirEnt` carried only a name and a kind — it would
have had to keep its per-volume collectors purely to recover a size column, which is the dispatch
this layer exists to delete. `DirEnt` now carries `size: u64` and `mtime: Option<VfsTime>`, where
`VfsTime` is a small **VFS-owned** stamp: the FAT backend decodes its on-disk `DirEntry::mtime()`
into it (so no FAT type crosses the trait boundary) and the native backend answers `None`, which the
renderer shows as a dash rather than a fabricated date — §3.2's "the backend answers for its own
medium" applied to time. An all-zero FAT stamp is also `None`: that is FAT's "unset", not 1980.

`read_dir` also stopped presenting `.`/`..`. The resolver is lexical, so a dot entry has no meaning
in this namespace; both deleted shell collectors filtered them, and the filter moved to the one
place that owns it rather than disappearing.

### 12.4 Deliberately NOT in this arc

This was plumbing unification, not new filesystem features. No new on-disk format, no new mount
grammar (the `/`, `/boot`, `/usb` convention already in the tree is followed, not replaced), and **no
write-enablement anywhere**: the read-only postures stay exactly as ruled, and §12.5's `ro` leg
asserts that a backend which implements no write methods refuses every mutating verb through the
table.

Still FAT-direct, and named here so the remaining gap is visible rather than implied: the JD12
**glob** expansion (`cat *.MD`), and the mutating/inspecting FAT verbs `stat`, `cp`, `mv`, `rm`,
`mkdir`, `head`, `tail`, `find`, `du`, `hexdump`, `touch`, `append`, `write`, plus `cd` (whose cwd is
still a FAT 8.3 path). `SYS_OPEN` and the `genet` `/fs/usb` route remain follow-up adoptions as
before. x86 is unchanged by design: `fs/vfs.rs` gates both backends to aarch64, so that arch has no
mount table to route through and exactly one FAT volume to confuse.

> **THE SHIM THAT SENTENCE AUTHORISED IS RETIRED — 2026-09-15 (QUARRYX86).** The clause above ("x86 is
> unchanged by design … no mount table to route through") stopped being true when VFSROUTE (orin 17)
> made `shell::vfs_mount_table` arch-neutral, and §13.3 *"x86 has a namespace now"* superseded it —
> but it kept being CITED, by code nobody had re-read since. `video/quarry/live.rs` carried three
> `cfg(target_arch = "aarch64")` shims whose x86 twins answered nothing: `collect` returned
> `Err("no VFS mount table on this arch yet (vfs.md 12.4)")` — naming this section by number — while
> `mount_prefixes` returned `Vec::new()` and (before SR3) `volume_gen` returned `0`. `quarry.md` §3.1
> repeated the reasoning in prose. What convicted them was a measurement, not a reading: VIDSMALL's
> SR3 capture (`3291384b`) prints `:: QUARRYSTAMP: … live_mounts=3 …` and `[quarry] open volumes
> mounts=[] roots=[] tree-rows=0` in the SAME boot — three volumes in the table, none in the file
> manager. All three shims are now ONE arch-neutral body each (R16 no board-named twins; LAWS §3 ONE
> OS), and the section of that file contains no `target_arch` at all. **A §12.4 citation found
> anywhere else should be read as stale by construction: this section records what VFS-1 deferred,
> and §13.3 is where x86's answer lives now.** Fixture: `:: QUARRYVOL: … match=true -> PASS ::`
> (`video/quarry/live.rs::vol_selftest`, `witness`+`quarry`), which compares Quarry's list against
> `MountTable::prefixes()` read independently of the code under test.

### 12.5 The VFS-1 routing witness

`vfs1_routing_witness()` asserts the four claims the seam makes, against the **live** table the
shell builds, in the uncounted `:: VFS-1: … ::` idiom of the VFS-2/VFS-3 witnesses:

| leg | claim |
| --- | --- |
| `route /boot/VUG.ELF` | resolves to the **FAT** backend, mount prefix stripped (`rel=/VUG.ELF`) |
| `route /K3HELLO.TXT` | resolves to the **native UnaFS** backend, path intact |
| `boundary` | `/fatty.bin` and `/usbfoo` are **native** names, verbatim — a prefix claims a path only at a component boundary (§3.1). The negative a naive `starts_with` gets wrong |
| `ro-seam` | a backend implementing no write methods refuses `create`/`write`/`truncate`/`unlink` through the table with `Unsupported`, **and still reads** — read-only is the trait's *default* posture, not something a backend must remember to assert |

Measured on `./arroyo kernel8-test 210` (QEMU raspi4b, no stick attached, so the boundary leg
reports `usb bound=false` honestly):

```
:: VFS-1: route /boot/VUG.ELF -> vol=fat rel=/VUG.ELF :: PASS ::
:: VFS-1: route /K3HELLO.TXT -> vol=native rel=/K3HELLO.TXT :: PASS ::
:: VFS-1: boundary /fatty.bin,/usbfoo -> vol=native verbatim (usb bound=false) :: PASS ::
:: VFS-1: ro-seam create/write/truncate/unlink -> Unsupported, read still ok=true :: PASS ::
```

The routed `ls` is witnessed by the existing `:: ls1: ::` line, which now shows the mount-point row
the table synthesizes rather than a `usb_info()` probe:

```
:: ls1: /: K3HELLO.TXT K3PAT.BIN fat/ (2 file, 1 dir) ::
```

## 13. VFSROUTE (orin 17) — every file verb asks the mount table

**Authority.** Peter, 2026-09-06, on being shown that `ls` had been *made* to list the native
volume: *"should UnaFS not support ls? I'm confused that ls has to be made to list a dir. Should a
mounted file system not be listable? Sounds like we'll be adding each filesystem to ls so it
lists."*

That is the defect §12.4 had left standing, named precisely. §12 routed five verbs and listed the
rest as follow-ups; this arc routes **all** of them, on **both** arches, and deletes the per-verb
filesystem dispatch entirely.

### 13.1 The rule

A verb resolves its argument to an absolute path in the ONE namespace, hands that path to the mount
table, and calls the trait. Which filesystem answers is `MountTable::resolve`'s longest-prefix
decision and nothing else.

* **No verb names a filesystem.** `with_unafs` and `mount_read_volume` no longer appear in any verb
  or verb helper (census in §13.6).
* **No verb carries a `target_arch` gate.** `vfs_mount_table()` is arch-neutral; the two `cat`
  bodies, the two `ls` bodies and the two `read_el0_image` bodies collapsed to one each.
* **A backend that cannot perform an operation returns a typed error the verb prints** — never a
  silent fall-through to another volume. `rmdir` on the native volume is the worked example: the
  UnaFS crate carries no directory removal, so `NativeBackend` inherits the trait's default and the
  operator sees `-ENOTSUP`. Before this arc that keystroke walked `fat.rs` looking for the name on
  the **boot partition**.

### 13.2 What the trait gained

VFS-2 shaped a write surface for a *syscall*; a *shell* needs four more questions answered, and each
is a question about a VOLUME, so each belongs to the backend. All four default to a refusal, so a
backend opts in to a capability rather than remembering to refuse.

| method | default | FAT | native UnaFS |
| --- | --- | --- | --- |
| `write_veto() -> Option<&'static str>` | refuse | forwards to `BlockSource::write_veto` (the ONE definition FATVERB established) | `None` (journaled, read-write since K4) |
| `rename(from_rel, to_rel, principal)` | `Unsupported` | `rename_entry` in-parent, `move_entry` across | one CoW transaction (`unafs::rename`) |
| `remove_dir(rel, principal)` | `Unsupported` | `fat::remove_dir`; non-empty → `Backend("not-empty")` | **not implemented** — the crate has none |
| `remove_attr(rel, key, principal)` | `Unsupported` | **not implemented** — FAT has no typed attributes | `remove_attribute` |
| `volume_bytes() -> Option<u64>` | `None` | the BPB's volume size | `None` (no published total) |
| `describe() -> Option<String>` | `None` | the geometry line the retired `fatinfo` printed | `None` |
| `volume_id() -> Option<u64>` | **no default — required** (VOLID) | `Some(fnv("vfs:fat:" ‖ source ‖ BS_VolID ‖ cluster count))`; `None` if the volume will not mount | `Some(fnv("vfs:unafs:"))` — one global mount per machine |

`MountTable` gained the matching resolve-then-dispatch conveniences plus `volume_name(path)`,
`same_volume(a, b)`, `volume_id(path)` and `rows()` (one tuple per mount: prefix, volume, veto,
capacity, description — the five facts `df`/`mount` render and the only five they know).

**A cross-volume `rename` is refused by the TABLE, not by a verb.** A backend receives
volume-relative paths and cannot tell that the other end lives elsewhere, so `MountTable::rename`
compares the two resolved backends and returns `Unsupported` when they differ. `mv` prints
*"cross-volume move is not supported (copy with `cp`, then `rm`)"* — the same answer the old verb
gave for the native/FAT pair, now true for every pair of volumes the machine will ever mount.

#### 13.2.1 What "the same volume" means (VOLID, orin 18 — rmbp 15 condition C1)
> **SUPERSEDED (BOOTROOT, orin 22, branch `exec-orin22-bootroot`).** The per-board root knob this
> section describes — `UNAOS_SDMMCROOT=1` / cargo `sdmmcroot`, its file-tail section in
> `arch/aarch64/sdmmc_tegra.rs`, its hard-coded `BlockSource::SdMmc` constructor in `fs/vfs.rs`
> and its statement in `shell::vfs_mount_table` — is DELETED. Nothing below is edited away: the rows
> record what was true and why, and remain the history of how the fault was found. What replaces it
> is `fs/bootdisk.rs`: the kernel is told nothing about where it came from, brings up every disk
> driver the board has, enumerates every FAT volume on every source, and finds the ONE file whose
> bytes are this running kernel's own `.text` window. That disk is the hard drive; `/`, `/boot` and
> `/apps` bind to it. Zero disks or no match prints one witness naming what was looked for and what
> was found, and the mount table is EMPTY (the verbs answer `-ENODEV`); two or more matches REFUSE
> rather than guess. No board, slot, bus, serial, card geometry, boot method or knob is in the
> decision.


That comparison has been three different things, and only the third is an identity:

1. **the two backend POINTERS** — too fine. One medium bound at two prefixes is two objects, so a
   plain in-volume relink read as a cross-volume move.
2. **the two VOLUME NAMES** — wrong in *both* directions, and the reason this section exists.
   `sdmmc_root_bind` binds the Orin's card as `"card"` at `/` and as `"fat"` at `/boot`, so one
   physical card read as two volumes and `mv /A.TXT /boot/B.TXT` was refused on exactly the
   configuration the bench flies. The converse is worse: two different media typed one name would
   read as ONE volume, and a rename between them relinks a directory entry to a name that means
   nothing on its volume. A name is an argument the mount site typed, never a fact about the medium.
3. **`volume_id()` — the backend's own STORAGE IDENTITY**, which is what the question always meant.

**Identity is over `(DEVICE, FILESYSTEM)`, never the device alone.** The device alone fails on the
Pi, which mounts UnaFS at `/` and the FAT program volume at `/boot` off *the one physical card*
(`drivers/emmc2.rs` registers it as `BlockSource::Default` and sizes the UnaFS volume from the same
geometry). So every implementor mixes a **domain tag** naming its filesystem before it mixes
anything about the medium, and two filesystems on one card are unequal by construction. The FAT
adapter then adds the block source *and* the mounted volume's own fingerprint —
`FatFs::volume_fingerprint()`, `(BS_VolID, count_of_clusters)`, the same primitive the aarch64
`UNAFS.ATR` ACL store binds to. It deliberately does **not** use `fat::volume_serials()`: that is a
device-wide census, a deliberate superset for the boot-device guard, so two partitions on one device
would share its id set — the same defect one layer down.

**`Option`, and no default.** A constant default would make every non-overriding backend the same
volume as every other, which is the corrupting direction; a name-derived default is defect 2 again.
So the method is required, and `None` means *"I cannot establish this volume's identity"* — **never
equal to anything, including another `None`.** `fs::vfs::same_storage(a, b)` is the one
interpretation of the contract (`same_volume` reports it, `rename` enforces it, so the two cannot
drift): object identity first — the same backend object is the same storage, which keeps the
relation reflexive and keeps a `None`-answering backend usable inside its own mount — then
`Some(a) == Some(b)`.

**Where it is measured.** The `vfsroute` transcript prints `:: volid: … ::` census lines
unconditionally — each mount's `id=`, and `same=` for every pair of mounted prefixes — and carries
two legs. `vfsroute.samevol` convicts `same_volume` against an oracle taken from the probe file's
`stat` under both prefixes, never from `same_volume` itself (which is what the transcript did
before, so a wrong router moved the expectation and the answer together). `vfsroute.alias` *builds*
the C1 shape in a scratch mount table — one block source under two names, which must be the same
volume, and a different source under the identical name, which must not be — because no board the
QEMU gates can boot mounts that shape.

**`mv` asks the write veto BEFORE the namespace question** (rmbp 15 N1). The order is the diagnosis:
on a read-only card both refusals are true and the operator sees only the first, and *"cross-volume
move is not supported (copy with `cp`, then `rm`)"* recommends a workaround that cannot help on a
volume admitting no writes. The final order is **argument validity → write veto (on the source) →
namespace**. The destination gate the old order ran is subsumed, not dropped: once `same_volume` has
passed, the destination is the same medium, and `write_veto` is a pure function of the `BlockSource`,
which is one of the terms `volume_id` mixes.

**Two bounds on `same_storage`, recorded so neither is rediscovered (rmbp 15, 2026-09-06).**

*The `addr_eq` floor assumes NON-ZERO-SIZED backends.* It is sound for every backend that exists,
because distinct live non-ZST objects have distinct addresses. A future zero-sized backend breaks it:
two ZST instances can share an address, and `same_storage` would then answer TRUE for two genuinely
different volumes. A ZST backend must therefore either carry a real `volume_id()` or not rely on the
floor.

*Cost.* `volume_id()` calls `fat::mount_source`, so one `same_storage` costs up to two mounts, and a
mount is about three sector reads (LBA 0, the GPT header, one BPB sector per MBR partition — the
figure measured for the C15 knob-cost question). Bounded and irrelevant for `mv`, which asks once. It
would matter if anything ever asked inside a loop; nothing does today.

### 13.3 x86 has a namespace now — and since X86BIND it is BOUND BY CONTENT

> **X86BIND (2026-09-15) superseded the arm this section described.** The `#[cfg]` split is gone:
> `vfs_mount_table` calls `fs::bootdisk::bind` on BOTH arches, so `/`, `/boot` and `/apps` on x86 are
> the disk this kernel was FOUND on, exactly as on the Pi and the Orin, and every other enumerated
> FAT disk is home soil at `/volumes/<LABEL>`. The one arch-specific statement left is an
> INSTRUMENT, not a policy — the `READ_BIND` stamp, which exists only on x86 (§13.4).
>
> Measured on the AHCI fixture (`UNAOS_WC=1 UNAOS_AHCI=1 UNAOS_QEMU_FULL=1 ./arroyo test 90`, rc=0),
> where the ESP carrying `kernel.elf` is the `ide-hd` on q35's controller:
>
> ```
> [vfs] root = boot volume serial=0xfabe1afd source=ahci5 match=/kernel.elf matches=1 … ahci5=present ::
> [vfs] resurvey n=1 ms=2376 bound_on_pass=2 … SO38: a no-root survey is not cached … ::
> :: X86BIND: root=ahci5:/kernel.elf serial=0xfabe1afd by=content bootinfo=0xfabe1afd agrees=yes mounts=4 layout=true -> PASS ::
> ```
>
> `/`, `/boot` and `/apps` carry ONE volume id (the ESP); the SD card is listed beside them at
> `/volumes/UNAOS SDHC4`, not bound as root. `bootinfo=`/`agrees=` are OBSERVATIONS — root is a byte
> comparison and never a serial (§14, LAWS §3). Go-red: flipping the loader's serial moves
> `agrees=yes` to `agrees=no` and leaves the verdict at PASS.
>
> The paragraph below is kept as the record of what the x86 arm used to do.



`vfs_mount_table()` was `#[cfg(target_arch = "aarch64")]` from VFS-1 — because the Pi came first, not
because a mount table is an aarch64 idea. That gate is what forced every verb to carry two bodies.

On x86 the table binds **the program source** (`block::program_source`, resolved through
`open_read_volume` so the FATVERB `READ_BIND` instrument is stamped exactly as it was when each verb
mounted for itself) at `/` and `/boot`, and — since LAYOUT — at `/apps`, that volume's `APPS/`
directory. This is the multi-prefix shape `sdmmc_root_bind` already uses on the Orin, honest for the
same reason: `/boot` and `/apps` ARE mount points, so `ls /` showing them is a fact, not decoration.
All three carry the SAME volume name: `same_volume` compares constructor strings, so a distinct name
would make one medium read as several volumes ([`layout.md`](layout.md) §5.1).

An arch with no volume returns an EMPTY table and the verbs say `no filesystem mounted (-ENODEV)` —
better than the old `no FAT filesystem (NoDisk)`, which named a filesystem the operator never asked
about.

### 13.4 FATVERB is preserved, and moved to the layer that owns the question

FATVERB's law is that a file verb binds the PROGRAM SOURCE and that a write verb consults a gate
before it starts. Both still hold; the gate simply asks the right thing now.

* The write gate is `MountTable::write_veto(path)` — the veto of the volume **the path resolves
  to**, asked before any multi-step verb begins. On a machine with two writable volumes in one
  namespace that is the difference between gating the volume you are about to write and gating a
  different one. It still stamps `WRITE_GATE` and still writes the two-sink refusal
  (`REFUSED READ-ONLY` on the panel, the census on serial), so `fatverb_storage_witness` reads the
  same instrument.
* **X86BIND made `fatverb.readvol` a CENSUS instead of an identity.** The leg used to require that
  the read verbs and the exec probe bound the SAME handle. That was right while both asked the same
  question through the same ladder; once the READ side binds the disk found by content and the exec
  probe stays on `mount_program_source` — deliberately, see the next bullet — the two independent
  producers are entitled to DISAGREE, and on the AHCI fixture they do: `exec=sdhc read=ahci
  same=false`, because the loader's ladder points at the SD reader and the kernel was found on the
  SATA ESP. The leg now passes on both sides having BOUND something (each counter advanced, neither
  handle `never`) and PUBLISHES the agreement on its own line:
  `:: [fatverb] readvol census: exec=<h> read=<h> same=<bool> exec_ran=<b> read_ran=<b> handles=… ::`.
  A disagreement is a fact about the machine; failing on it would assert that root-by-content must
  agree with the answer BOOTROOT exists in order not to trust.

* The **exec probe** (`FatVolume::is_file`) deliberately keeps binding `mount_program_source()`
  itself and walking FAT directly (`fat_path_is_file`, the one FAT-direct walk left in `shell.rs`).
  That is not an oversight: the witness compares the probe's stamp with a read verb's, and its value
  is that the two are INDEPENDENT producers. Route the probe through the table as well and the leg
  becomes an expression compared with itself — the exact defect FATVERB's own note records the first
  cut of that witness making.

* **WRITEGATE2 (2026-09-22) made `fatverb.writegate` ask THE VOLUME IT WRITES, and R59 is what
  exposed it — the readvol correction above, run again one leg down.** The leg sampled its veto from
  `fat::mount_program_source()` and then fired the REAL write verb, `fs_rm`, which routes through
  `vfs_write_open` and is therefore gated on THIS SECTION'S FIRST BULLET: the veto of the volume the
  PATH resolves to, which on the fixture is ROOT, the disk `fs::bootdisk` finds BY CONTENT. Those
  are two volumes exactly when the two producers above disagree, and on the AHCI-install lane they
  do — root is the ESP on the SATA rung (`BlockSource::Ahci` -> `AHCI_VETO`) while the program
  source answers with the global/SDHC handle. Before R59 (rmbp-ledger B166, SDHCRW) made the SD card
  READ-WRITE by default the two happened to agree, both read-only, and the leg passed BY
  COINCIDENCE; R59 turned the program source's answer into `None`, the coincidence broke, and the
  gate10 capture read `:: TSTE: fatverb.writegate -> FAIL (got gate_ran=true gate=refused-ro
  veto=none …) ::` on an image that was behaving correctly in every respect. **The rule is: THE
  VOLUME WRITTEN IS THE VOLUME ASKED.** The leg now takes ONE sample of `fs::bootdisk::locate()` —
  `Found::source`, so the handle it prints and the veto it compares cannot drift apart — and holds
  the gate to `BlockSource::write_veto` on that source. It is NOT weakened to "any gate answer
  passes": a READ-ONLY root must be `refused-ro`, a WRITABLE root `admitted` or `declined`, and
  `gate_ran` is unchanged. Both vetos stay on the wire, the readvol way, on a line of their own:
  `:: [fatverb] writegate census: root=<h> veto_same=<b> gate=<g> gate_ran=<b> veto_src=<…>
  veto_root=<…> handles=… ::`, so `veto_same=false` on the AHCI fixture is a measured fact about the
  machine rather than a red. Three lanes, each once under `UNAOS_QEMU_FULL=1`, all `mode=full
  completion=complete`: AHCI-install `root=ahci veto_same=false gate=refused-ro -> PASS`, beside the
  verb's own `:: [fatverb] rm -> REFUSED READ-ONLY (volume=boot path=/$FATVERB.$$$ …) ::`; default
  `root=global veto_same=true gate=admitted -> PASS`, with no `rm` refusal line at all; `test-fat
  sf`, whose root IS the writable medium, `root=global veto_same=true gate=admitted -> PASS`.

#### 13.4a STORWAIT — the storage wait waits for THE BOOT MEDIUM, not for any disk (2026-09-15)

`fatverb_storage_witness` owns the one bounded wait on x86, and `x86bind_witness(settled=true)` is
driven off its expiry — so whatever that wait asks IS the tree's definition of "enumeration is as
finished as it is going to get". It used to ask `drivers::block::program_source().is_some()`: *has ANY
program source answered.* On a board with a second block device that is the wrong disk's answer, and
the rMBP is that board — `sdhcblk` is default-on and the builder attaches `sdhci-pci` + `sd-card`, so
the internal SD reader answers on the FIRST pass. Measured at `a1e50849` on `UNAOS_WC=1
UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`: `waited=0ms`, the survey and the witness both latch at
serial lines 550/560, and the kernel-carrying superfloppy publishes hundreds of lines later — so the
boot published `X86BIND: root=- reason=kernel-not-found-on-any-volume -> FAIL` about a machine it had
not yet been shown, TSTE came in 16/2, and one mount row existed where three should. **The contract is
now the boot medium's ENUMERATION, and the wait ends for exactly one of three named reasons, published
as `settled=` on its own `:: [fatverb] storage settle: waited=<n>ms settled=<r> handles=<census> ::`
line**: `found` — the bootdisk survey has BOUND a volume carrying this kernel, so nothing arriving
later can improve the answer (this is also the aarch64 path, where the medium is the card the kernel
was read from and is up before the first pass: `settled=found`, `waited=0ms`, pass 1, unchanged);
`usb` — no root yet, but the bus has gone quiet (`xhci::enumeration_in_flight()` false — no root port
mid-enumeration and none queued, the same predicate `service_storage` paces its own deferred SCSI
bring-up on) AND the block layer's USB registry has published at least one disk, so a survey now is a
survey of the whole machine; `ceiling` — `STORAGE_WAIT_MS` (30 s) expired, unchanged, and the wait
still TERMINATES IN A LINE rather than in silence. The SD reader's presence satisfies none of the
three: it is still surveyed, still mounted and still LISTED as home soil, it is simply no longer
mistaken for the end of enumeration. After the fix the same leg reads `waited=141ms settled=found`,
`X86BIND: root=global:/KERNEL.ELF … by=content -> PASS`, TSTE 24/0, three mount rows on one volume id.
`settled=` rides a SECOND line rather than being folded into the `storage witness:` line above it
because that line is pinned verbatim by `scripts/specs/x86-fat.spec:156`, whose regex fixes
`waited=[0-9]+ms` ADJACENT to `handles=` with no slack anywhere along it.

**STORWAIT2 (2026-09-16) added a THIRD conjunct, and it is a VETO ahead of both reasons rather than a
fourth reason:** `drivers::xhci::storage_pending_any()` — STORSLOT's per-record predicate, true while
a claimed mass-storage device has not finished its SCSI bring-up — because "the BUS is quiet" and
"the DISKS are up" are two different facts and only the first was being asked (enumeration drains
BEFORE the deferred SCSI chain runs, and `service_storage` brings up one record per main-loop pass),
so on a two-stick machine `found` released on the first disk and the one-shot `volid` census missed
the second (STORSLOT's STOP 1: `USBREG: publish … ix=1` at serial line 1174, the census at 1095).
`STORAGE_WAIT_MS` is unchanged and a pending bring-up can only DELAY the witness, never release it;
the vocabulary gains `pending` for the ceiling that expired with one still in flight, which is a
different fact from a ceiling on a machine that never had a disk. A board with no xHCI answers
`NotReady` -> `false` and is never held (QEMU `raspi4b`), so the aarch64 `settled=found`, `waited=0ms`
on pass 1 above is untouched.

### 13.5 What stopped being printable, and why that is the arc working

Three FAT-specific facts left the output, because a trait that could carry them would be a FAT
trait: `rm`'s freed-cluster count, `stat`'s attr byte / first cluster / directory-slot LBA, and
`ls`'s canonical 8.3 re-spelling of a typed name. `stat` prints `volume:` instead — which volume
answered, the fact the old output could not express. The forensic pair is unchanged and
volume-honest: `hexdump` for a file's bytes, `dd if=<lba>` for a raw sector, `fdisk -l` for device
geometry.

Gains, for the same reason: **glob works on every volume** (the expander walks
`MountTable::read_dir`, so `cat *.TXT` reaches the native volume, which it silently could not
before), and **`cp` works across volumes** (the read side asks one backend, the write side another —
the old verb held one `FatFs` and both ends had to be on it).

### 13.6 The census

`unaos/crates/kernel/src/shell.rs`, base `dc683c40` → this arc:

| predicate | before | after | where the survivors live |
| --- | --- | --- | --- |
| `mount_read_volume` | 19 | **0** | — (the helper is deleted) |
| `with_unafs` | 17 | **9** | the `snap` verb family (snapshots are a UnaFS FEATURE, not a file verb) and the RELICS transcript |
| `fs::fat::mount*` | 10 | **8** | the x86 table builder's program-source mount, the exec probe, the FATVERB witness's independent veto read, the `/usb` presence probe in the table builder, `fdisk -l` (device geometry), the `storm` stress writer, 2 comments |

Inside `dispatch_command`'s own match body: `with_unafs` 0, `mount_read_volume` 0,
`fs::fat::mount*` 1 — the `fdisk -l` arm, which prints DEVICE geometry and is entitled to name a
block source.

### 13.7 The VFSROUTE transcript

Arch-neutral legs, in the `:: TSTE: <name> -> PASS/FAIL ::` shape. Each drives the REAL verb through
`witness_capture` (a heap-only console, dropped on return) and asserts against a fact read off the
mount table — never against the verb's own return value.

**What makes them two-sided.** The failure this arc prevents is a verb answering off whichever
volume it happens to hold. So the legs take a PROBE NAME off the root volume's own listing and then
require it to appear under a different prefix **iff** the two prefixes resolve to the same volume.
On aarch64 `/` is native and `/boot` is the boot FAT, so a verb that kept its FAT-direct body shows a
native file under `/boot` and the leg reds; on x86 the two prefixes ARE one volume and the same
expression demands the opposite answer. Neither arch's leg can pass by being stuck.

| leg | claim |
| --- | --- |
| `vfsroute.route` | every mounted prefix resolves to its own volume, and `/fatty.bin` / `/usbfoo` resolve to the ROOT volume — the boundary rule a naive `starts_with` gets wrong |
| `vfsroute.ls` | the probe appears under `/`, and under `/boot` iff same volume |
| `vfsroute.cat` | the probe reads under `/`, and under `/boot` iff same volume |
| `vfsroute.stat` | `stat` NAMES the volume that answered, and its size equals the size `ls` reported for the same object — two verbs, one fact |
| `vfsroute.refuse` | `remove_attr` on a FAT path is exactly `Unsupported` through the table (typed attributes are a UnaFS feature the FAT backend does not implement), and `remove_dir` on the root volume is a typed error from the volume that owns the path |
| `vfsroute.touch` (aarch64) | `touch` lands on the native volume and `ls` — a different verb — sees it |
| `vfsroute.mkdir` (aarch64) | `mkdir` at that name is `-EEXIST` and the name is still a FILE: the ROUTING proof (a `mkdir` riding `fat.rs` would not find the name on the boot partition and would create a directory and report success) |
| `vfsroute.rmdir` (aarch64) | `-ENOTSUP`, and nothing anywhere is removed: the CAPABILITY proof |
| `vfsroute.rm` (aarch64) | both gone AND the root carries no `VFSR*` entry — the self-clean, asserted rather than assumed (`k3_mount_selftest` bit5 fails on a leaked fixture) |

The aarch64 legs work only in root-level FILES and never create a directory, for the reason RELICS
recorded: the UnaFS crate cannot remove one, so a leaked `/VFSRD` would be a permanent K3-mount red
on any metal Pi from its second boot onward.

Call sites: aarch64 after `emmc2::probe()` (the `midden_witness` tail), x86 from
`fatverb_storage_witness` — the two moments each board actually has volumes to route to.
`midden_witness`'s own x86 site is at boot step 5, before `pci::init` and the storage publish, where
a routing leg would assert against an empty namespace and be dead rather than quiet.

### 13.8 RMDIR (SO18) — the native volume removes directories now

> **This subsection SUPERSEDES two sentences above it, and they are left in place as history.**
> §13.2's table row reads `remove_dir … native UnaFS: **not implemented** — the crate has none`, and
> §13.7's `vfsroute.rmdir` row reads `-ENOTSUP … the CAPABILITY proof`. Both were true and both are
> now false: the crate has a `rmdir`, `NativeBackend` implements the trait method over it, and the
> `-ENOTSUP` a `rmdir /D` printed on every board whose root is UnaFS is gone.

**What was missing, and where.** VFSROUTE gave `VfsBackend::remove_dir` a refusing default so a
volume that cannot remove a directory says so in the type system instead of falling through to some
other filesystem. `NativeBackend` inherited that refusal — not as a posture, but because
`unafs::UnaFS` carried no directory removal at all (`unlink` answered `IsADirectory` for every
directory, unconditionally). So FAT was the only volume in the namespace that could remove one, and
two things followed that LEDGER SO18 records: no positive native `mkdir` transcript could exist (a
created directory could never be cleaned up, and `k3_mount_selftest` bit5 reds on a leaked fixture),
and `mv -f` onto a native directory destination could not tree-replace.

**The primitive.** `UnaFS::rmdir(parent_id, name) -> Result<u64>` in `unaos/libs/fs/unafs/src/fs.rs`,
written as `unlink`'s twin because that is what it is: a UnaFS directory is an object whose data is a
serialized `Vec<DirEntry>`, and unhooking its NAME is byte-for-byte the same work as unhooking a
file's. `unlink`'s blanket refusal was never about the mechanism — it was about the one question
`unlink` could not answer, *is this safe*. `rmdir` answers it (the directory must be EMPTY) and then
runs the same removal: scrub the catalog, unhook the entry, release the child's own entry-list
blocks, its spilled attributes, its inode block and its inode-map slot — all inside the ONE CoW
transaction the closing `maybe_commit` flips, so there is no orphan window.

Two details are load-bearing:

* **Emptiness is read through `ls`, never off `size`.** A directory that once held entries and had
  them all removed carries a NON-ZERO `size` — the serialized empty vector — so a `size == 0` test
  would refuse a legitimately empty directory. The host KAT
  (`tests/mutation_logic.rs::rmdir_removes_an_empty_directory_and_round_trips_its_blocks`) drives
  exactly that state and asserts `size > 0` before the successful removal.
* **`DirectoryNotEmpty` is a NEW error variant, distinct from `IsADirectory`.** `unlink` refuses a
  directory because of its KIND; `rmdir` refuses one because of its CONTENTS. A caller that cannot
  tell those apart cannot print the two different things an operator has to do about them.

**The trait method.** `NativeBackend::remove_dir` in `fs/vfs.rs` is `unlink`'s body with one question
added and one swapped. It authorizes FIRST through the same `native_write_authz` — the same U6
`owner` / `grants:<principal>` rows and the same `RIGHT_WRITE` bit, because a directory is an object
with an ACL like any other and removing one is a write to it. Its refusals are the trait's stated
contract, not new spellings:

| target | answer | shell renders |
| --- | --- | --- |
| a FILE | `NotADirectory` | `not a directory (-ENOTDIR)` — use `rm` |
| the VOLUME ROOT | `IsADirectory` (`native_parent` finds no leaf to unhook) | `is a directory (-EISDIR)`; `fs_rmdir` catches `/` earlier and says `-EBUSY` |
| a NON-EMPTY directory | `Backend("not-empty")` | `directory not empty (-ENOTEMPTY)` |
| a principal without the write right | `Denied` | `permission denied (-EACCES)` |

`Backend("not-empty")` is MAPPED from the crate's `DirectoryNotEmpty` rather than decided out here by
a locate-first re-scan, and that is deliberate: the emptiness test and the removal have to be inside
the crate's single transaction. A check made in the adapter would be a TOCTOU window between two
mount calls.

**The witness.** `rmdir_unafs_witness` (file-tail append in `fs/vfs.rs`, `witness`-gated, wired into
the u7 launcher chain immediately after `vfs2_native_write_witness`) drives the live card through the
real `MountTable`: create `/RMDIRW` owned by a non-kernel principal, plant a file in it, prove the
non-empty refusal leaves the child alone, prove the file and root refusals, empty it, prove a
STRANGER is refused, let the owner remove it — then `force_remount()` and re-read, so the PASS line
is a claim about the CARD and not about one mount's in-RAM tree. One uncounted
`:: RMDIR-UNAFS: … -> PASS ::` line; honest skip where no unafs volume is present. Go-red is by
mutation: delete the emptiness test in `UnaFS::rmdir` and the non-empty leg succeeds, which reds the
line and (via mbench's default `-> FAIL` forbid) the leg.

**What §13.7's transcript became.** `vfsroute.rmdir` asserted `-ENOTSUP` against a FILE target
(`/VFSR1.TXT`) and called it the CAPABILITY proof. That answer no longer exists anywhere, so the
leg's CLAIM moved with the capability: it now requires `-ENOTDIR` and the name still listed. The
ROUTING half it was really carrying is untouched and still two-sided — a `rmdir` riding `fat.rs`
would not find `VFSR1.TXT` on the boot partition at all and would say `-ENOENT`, so `-ENOTDIR` can
only have come from the volume that owns the path.

The transcript's own residual — *"there is no positive native `mkdir` transcript, and there cannot be
one until the crate can remove a directory"* — is CLOSED, and the doc comments in `shell.rs` that
stated it (`fs_rmdir`, the RELICS `mkdir` leg, `vfsroute_native_witness`) say so. The legs there are
deliberately left non-mutating: each is two-sided as written and its subject is routing, while the
positive `mkdir`+`rmdir` pair is carried on the wire by `rmdir_unafs_witness`, which creates,
refuses, removes and re-reads across a genuine remount. Folding a positive pair into the VFSROUTE
transcript as well is a queue row, not a one-line edit.


### 13.9 DIRNS (LEDGER SO20) — `SYS_OPEN` takes a path, on both arches, through one resolver

Until this arc every file EL0 could name lived in the volume root. `SYS_OPEN` took an 8.3 **leaf**:
`MAX_NAME` was 12 and aarch64 called `find_located`, while x86 compared the name against two static
tables and, knob-on, submitted a root 8.3 name to the storage service task. LOGIN M2 (`e16e04aa`)
took the first step behind the `login` knob, on aarch64 only, so `/home/<user>` could exist. DIRNS
makes it the **default** and makes it **shared**.

**The resolver is `fs/vfs.rs`, not either `syscall.rs`.** The two arches reach it from different
contexts — aarch64 from `sys_open` itself, which may mount and walk; x86 from the storage service
task, because its IF-masked handler cannot (`irqstorage.rs`'s `Stat` says so in as many words) — so
the shared thing could not be a syscall helper. `el0_locate(fs, path, create, &mut created)` walks
the literal FAT directory tree from the volume root and returns the entry plus its on-disk
`(dir_lba, dir_off)`, the same triple `find_located` always returned. `el0_mkdir` and `el0_rmdir` are
its namespace twins. Each caller maps the resolver's small error enum into its own errno vocabulary
in one `match`, at the arch boundary, where the errno constants already live.

**It is deliberately NOT `MountTable`.** The brief for this arc asked for that route and it was
refused, for three measured reasons: `shell::vfs_mount_table()` builds a table **fresh on every
call** (on aarch64 that call runs `fs::bootdisk::locate`, which enumerates every disk and compares
the running kernel's `.text` against candidate files), there is no cached instance anywhere in the
kernel, and — decisively — `FatBackend::authorize_read` is the **foreign-volume posture**: one
world-readable mount capability for the whole volume, no per-file owners. Routing `SYS_OPEN` through
it would have *deleted* the U6/LOGIN owner ACL rather than preserved it. The mount table is the
shell's namespace; this is EL0's. They may converge the day a backend carries per-object owners, and
that is its own arc.

**What a path means.** The literal directory tree of the EL0 volume. `/a/b/c` and `a/b/c` are one
name — empty components are dropped — so a **bare leaf walks exactly the old root-only path**:
`el0_locate(.., "X", ..)` resolves `(parent = 0, leaf = "X")` and calls `locate_in_dir(0, "X")`,
which *is* `find_located("X")`, then `create_in_dir(0, ..)`, which *is* `create_in_root(..)`. That
identity is why every pre-DIRNS fixture is untouched: they all name bare leaves.

One asymmetry a reader must not trip over: `/apps/STAT.ELF` resolves because `APPS` is a **real
directory** on that volume, while `/boot/X` does **not** — `/boot` is a shell *mount prefix* for the
volume root (§13.3), not a directory in it. EL0's namespace is the tree; the mount table's prefixes
are the shell's.

**`..` is refused, not normalised** (`-EINVAL`), announced once per boot and **counted** for the
life of it (`el0_escape_refusals()`). Normalising would make the resolver's answer depend on a
path's spelling rather than on the tree — `A/../B` and `B` would be one name, and `A` would not have
to exist — and it would hand the confinement question to string arithmetic inside a syscall. The
namespace is walked downward from the root only, so there is no upward step to get right. The guard
is checked before the leaf test, so `A/..` is refused too. `.` is not special-cased: it is looked up
literally and misses.

**The x86 root-leaf collapse is a security step, not tidying.** That arch keys its EL0 owner ACL by
an index into the static `U10_NAMES` table (`OWNED_FILES`) — a byte comparison against constant
strings. The moment `SYS_OPEN` accepted paths, `"/OWNED.BIN"` stopped being byte-equal to
`"OWNED.BIN"` while still naming the same on-disk file: it would have missed the owner check and
then resolved on the live volume as an arbitrary public file. A private file readable by respelling
its name is a confidentiality break, and it is the same shape as the case-variant hole the dynamic
path's uppercase canonicalisation already closes. So `sys_open` collapses a single-component path to
its leaf (`fs::vfs::el0_root_leaf`) **before any table lookup**, and `"/OWNED.BIN"` takes the
owner-checked path it always did. Anything still carrying a `/` below that point has two or more
components and cannot be byte-equal to a table entry in any casing, so the case-variant exclusion is
unchanged for root names and vacuous for paths. aarch64 needs no such step — its ACL is keyed by the
entry's slot, which is the same slot however the name is spelled — but the collapse lives in `fs/`
because the property relied on ("these two spellings are one name") belongs to the namespace.

**What each arch gained.**

| | before DIRNS | after |
|---|---|---|
| `MAX_NAME` | aarch64 12 (40 knob-on), x86 12 | 40 on both |
| aarch64 `sys_open` | `find_located`, root only (knob-off) | `el0_locate`, default, no knob |
| x86 `sys_open` | two static name tables + a root-8.3 `submit_stat` | the same, plus a path through the service task |
| service-task ops | `find_located` by root leaf; `NAME_MAX` 12 | `el0_locate` by path; `NAME_MAX` 40; `MkDir`/`RmDir` added |
| x86 `O_CREAT` by path | did not exist | creates the leaf in its parent, then re-stats |
| owner ACL | aarch64 `(dir_lba, dir_off)`; x86 name-id | unchanged on both |

**What it did NOT do, named so it is visible rather than implied.** No syscall number is minted —
`MkDir`/`RmDir` are service-task ops with kernel-side callers, not a `SYS_MKDIR`. x86 gains the
namespace **without owner attributes**: a path-created file there has no owner row at all, because
`OWNED_FILES` is indexed by name-id and a path has none, so the x86 fixture prints `acl=n/a(SO35)`
and the aarch64 fixture carries the real ACL leg. On aarch64 a path-created file's owner row still
lives for the boot only (the native rebuild key is an 8.3 root name). Both are LEDGER **SO35**, which
DIRNS widens rather than closes.

**The witnesses.** One `:: DIRNS: … -> PASS ::` per arch. aarch64 (`arch/aarch64/syscall.rs`, file
tail, chained into the u7 pass) drives `open_locate` — the entry `sys_open` itself calls — over the
live EL0 FAT volume: `abs` (a root file by absolute name), `nested` (two `mkdir`s, create, write,
**re-open by path, read the bytes back**), `escape`, `acl` (the real `OWNED_FILES` table: owner
admitted, stranger refused, at a node two directories down), `root` (the bare leaf still names the
same entry). x86 (`arch/x86_64/syscall.rs`, file tail, beside the S7 witness it generalises) enters
at `sys_open_dynamic` on a scratch private row — the S7/S8 idiom, because the ring-3 name pointer is
CFU-1's seam, not this fixture's — and carries `abs`, `nested`, `ocreat`, `escape` and `collapse`.
Both are self-cleaning at both ends and therefore idempotent across boots and power cuts.

**Go-red**: pin `el0_walk`'s `parent` to `0` — the root-pinned resolver — and `nested` goes FAIL
(measured on the x86 leg: `nested=FAIL ocreat=FAIL root_alias=true -> FAIL ::`, run rc=1; reverted,
`vfs.rs` byte-identical afterwards). **The first go-red did not fire on `nested`, and the reason is
worth more than the fix**: the fixture's SETUP walks the same resolver its CHECK does, so a
root-pinned build creates `DEEP.TXT` in the volume root and then reads it back from the volume root,
self-consistently — `nested=ok` on a build with no namespace at all. Only `ocreat`, which carries an
explicit "and NOT in the root" control, caught it. Both fixtures' `nested` legs now carry that
control too (`root_alias`), which is what makes them able to fail. A fixture whose setup and
assertion share the mechanism under test measures nothing about that mechanism.

**Placement is load-bearing, and it was measured.** The aarch64 fixture runs DEAD LAST in the u7
chain, after BANDY. Parked mid-chain beside `rmdir_unafs_witness` it cost the Pi leg three witnesses
across two runs — ERET-SCRUB first-entry, U6b, the u7fix park margin — and ~5 300 guest lines of the
300 s wall, while the same leg at the base commit was 126/126: its FAT directory I/O was contending
for the EL0 volume's mount loan and for wall time with fixtures that were still running. Moved to
the tail, the leg is 126/126 with DIRNS PASS. A witness that perturbs the run it is measured in is
not free, and on a shared volume the cost lands on somebody else's fixture.


## 14. BOOTROOT (orin 22) — what `/` IS, and why the kernel is not told

§4's namespace of record answered "what is mounted where" with a per-board table. This section
replaces the aarch64 half of that answer with a question the kernel asks the machine at run time.

### 14.1 The direction

Peter, 2026-09-08: *"It is an OS booting off an SD card. The card is the hard drive. Every boot is
stone cold — no prefs, no special checks. Boot cold, boot dumb, presume nothing about the machine,
even though we keep booting the same machine."* The Pi/Orin difference *"should not matter in either
case."* And on being handed the boot medium's identity by a loader: *"WTF does it matter what method
I choose to boot? You are assuming too much."*

So: the kernel is **not told** where it came from. It brings up every disk driver the board has
(none behind a knob), enumerates the disks, and finds the one that has THIS KERNEL on it, by
content. That disk is the hard drive. **No board, slot, bus, serial, card geometry, boot method or
knob is in the decision**, and `crates/kernel/src/fs/bootdisk.rs` carries no board `cfg` anywhere.

What it replaced was two answers written down in advance: an unconditional `NativeBackend` at `/`
(right for the Pi, a dead mount on the Orin — ledger A28, `ls /` answering `backend error:
unafs-mount`) and the Orin's `sdmmcroot` knob, which named the Tegra card. Both are deleted.

### 14.2 The window, and why it is `.text` at `_start`

`WINDOW` is **4096 bytes starting at the symbol `_start`**, and the two things compared are the
bytes at `_start` in the running kernel's memory and the bytes at the corresponding file offset in a
candidate file. Three properties make that symbol the right one, each measured rather than assumed:

* **It exists on all three link layouts** — x86 UEFI, aarch64 UEFI, and the Pi's flat bare-metal
  image, where `global_asm!` places it in `.text.boot` and `pi-baremetal.ld` puts that first at the
  load address. It is `#[unsafe(no_mangle)]` in every one, which is how a LIBRARY module names a
  symbol defined in the BINARY crate.
* **It IS the image entry point**, so it doubles as the anchor that maps runtime addresses to file
  offsets with no second assumption. On the aarch64 image `readelf -h` reports entry `0x64790` and
  `readelf -s` reports `_start` at `0x64790`.
* **`.text` is the only section whose bytes are the same in the file and in RAM.** Never
  `.bss`/`.data`: on the Pi the VideoCore firmware loads `kernel8.img` FLAT and early boot zeroes
  BSS and writes into the image region long before any VFS work. And it survives PIE relocation:
  the aarch64 kernel is `Type: DYN`, and `readelf -r` reports ZERO relocations whose offset falls in
  the `R E` segment `[0x61000, 0x150fb4)`.

### 14.3 The test, per candidate file

Every file with `size >= WINDOW` is a candidate; nothing about its name, extension, size or
directory is consulted. Its first bytes classify it:

* **ELF** (`\x7fELF`, 64-bit LE): parse `e_entry`, `e_phoff`, `e_phentsize`, `e_phnum`, read the
  program-header table (bounded, from further sectors when it does not sit in the first), and find
  the `PT_LOAD` containing the window. With `bias = _start_runtime - e_entry`, a segment's runtime
  base is `p_vaddr + bias` and the window's file offset is
  `p_offset + (window_runtime - (p_vaddr + bias))`, bounds-checked against `p_filesz`.
* **flat image**: entry at file offset 0 by the convention this OS's own build uses for one, so
  `file_off = window_runtime - _start_runtime`.

`WINDOW` bytes are then read with `FatFs::read_at` — a BOUNDED range read, never a whole file — and
compared. A candidate that is some *other* program (`VUG.ELF`, `STAT.ELF`) parses fine and yields an
offset computed from ITS entry; the bytes there are not this kernel's `.text`, so it does not match.

### 14.4 Counting — per DISK, and another one is HOME SOIL (HOMESOIL)

Peter, 2026-09-08: *"booting dumb means booting dumb. If it sees another UnaOS disk it is home soil
and nothing more."* And, on why the two must not be tied together: *"not making assumptions and not
tying them together, possibly staining the testing of the newer version."*

The walk visits every source and does not stop at the first hit. What it counts is **DISKS — block
DEVICES — not files**.

| what the machine has | outcome |
|----------------------|---------|
| one disk carries this kernel | bind it, `matches=1` |
| several disks carry it | the **FIRST in enumeration order is root**; every other one is HOME SOIL, mounted like any other non-root disk (§14.5a). `matches=N home=<src:path,…>` names them all. **No refusal.** |
| two copies on ONE disk | one disk ⇒ bind, and the witness says `files=2`. A decoy beside the real image changes nothing about which medium this kernel came off. |
| none | `[vfs] root -> NONE reason=…`, no `/`, `/boot` or `/apps` — the verbs answer `-ENODEV` (`vfs_read_target`, `shell.rs`). Never a guess at another disk. The non-root disks are still mounted: they are home soil whether or not a root was found, which is also what carries VFS-3's hot-plug behaviour forward. |

`reason` is one of `no-disk-enumerated`, `kernel-not-found-on-any-volume`, `walk-cap-hit` — so "no
disk at all", "disks but not this kernel" and "the walk ran out of budget before it could say" are
three different sentences, not one. **`reason=multiple-kernels` was this module's answer for one
afternoon and is DELETED from the vocabulary**, in the code and here: refusing to boot because a
second UnaOS card is plugged in is an assumption about the machine, which is the thing §14.1 exists
not to make. The loader's serial is not consulted by any of this (§14.7).

#### 14.4a One disk can wear two names — dedupe by DEVICE

`drivers::block::publish_usb_geometry`'s `#[cfg(not(all(target_arch = "aarch64", feature =
"baremetal")))]` variant — the one the **tegra** build compiles — stores the *same*
`BlockDeviceInfo` into BOTH `BLOCK_DEVICE` (read as `Default`) and `USB_BLOCK_DEVICE` (read as
`Usb`). One card, two source names. A walk keyed on the source would count it as two disks and mount
it beside itself.

`bootdisk::DiskId` = `(num_blocks, BS_VolID)` — the geometry `fat::source_blocks` reports plus the
mounted volume's own serial from `FatFs::volume_fingerprint` — is the CANDIDATE key, and it is a
question rather than an answer. Both fields are read from the *medium*, which is what makes two
handles onto one card agree; it is also what makes two **clones** agree. A card imaged byte-for-byte
from another carries the same `BS_VolID` and the same size, so a dedupe keyed on content alone
merges two real devices into one, hides the second from `/volumes`, and prints a witness claiming —
falsely — that one device wore two names.

**Identity comes from the ENUMERATOR, never from the bytes.** The answer is `fat::same_device`, the
one predicate the kernel has for this question:

```rust
pub fn same_device(a: &BlockDeviceInfo, b: &BlockDeviceInfo) -> bool {
    a.slot_id != 0 && a.slot_id == b.slot_id && a.num_blocks == b.num_blocks
}
```

`slot_id` is a registry fact — the xHCI slot the device enumerated on. A replug lands on a new slot,
two live devices never share one, and a clone cannot forge one. `num_blocks` closes the residual
slot-id-reuse window (a freed slot handed to some other, differently sized device does not match).
`drivers::block::BlockDeviceId` is deliberately **not** the key: its first field is `handle`, which
is exactly what differs between the two names for the one card.

The `slot_id != 0` clause is not an edge case, it is the Pi. `register_sd`, `register_sdhc` and
`register_tegra_sd` all stamp `slot_id: 0`, the xHCI "no slot" sentinel: a card that never
enumerated on a bus carries no enumerator identity at all, so two zero-slot sources are never
*proven* to be one device and the predicate refuses first, ahead of any comparison.

`bootdisk::admit` therefore collapses two sources into one disk — walked once, mounted once,
`aliased=usb->global` on the wire — only when that predicate proves it. Equal content **without**
the proof admits BOTH and says so: the `aliased=` field takes a third value,
`aliased=ambiguous:global?usb`. Two friends who look alike are two friends. Nothing is dropped
silently in either branch, and root stays first-found — mounting is not exclusive.

`video::prtscr::usb_backed` is the predicate's second caller. It compared `slot_id` inline until the
same arc; routing it through `fat::same_device` is a deliberate tightening (it gains the
`num_blocks` check and the explicit slot-0 guard), and it is the point of having one predicate:
two same-device tests that can drift apart is the defect class this closes.

`fs/bootdisk.rs`'s `homesoil_selftest` leg 5 executes all of it on synthetic `BlockDeviceInfo`
records that differ only in `slot_id` — a single-card QEMU machine can present neither a clone nor a
second slot — and carries a positive control on `same_device`, because a predicate that answered
`false` to everything would satisfy the negative clauses for free.

### 14.5 The layout over that disk

`/boot` is the FAT volume the kernel was found in. `/apps` is the SAME volume rooted at `APPS/`,
under the **same volume NAME** — a distinct name would make `same_volume("/boot", "/apps")` answer
false about one card, which is §13.2.1's C1 aliasing defect in a new spelling. `/` is that disk's
native UnaFS volume when it has one *and* the shared `unafs::MOUNT` is riding that disk; otherwise
`/boot`'s volume, so a card carrying only a FAT volume still has a root.

#### 14.5a The other disks — home soil, at `/volumes/<NAME>`, with their OWN write posture

Peter, 2026-09-08: *"what if the disk has a label? here again you are hard coding — `/usb0` and
`/usb1` are meaningless outside the kernel."*

Every enumerated disk that carries a FAT volume and is not the root is mounted at
**`/volumes/<NAME>`**, where NAME is the volume's own label read off the medium. **No bus, slot or
index appears in any path.** Which controller a card hangs off is the kernel's business; the witness
still carries `source=`, which is where that fact belongs. `/`, `/boot` and `/apps` are unchanged.

`/volumes` itself is **not a mount** — it is an ancestor of mounts. `shell::vfs_ls_collect` lists
such a path synthetically from the mount table (the first component of every prefix strictly below
it), so `ls /` shows `volumes` and `ls /volumes` shows the cards, and quarry gets the same rows
through the same seam. `/usb` therefore leaves `RESERVED_VOLUME_PREFIXES`: it named a path nothing
mounts any more, and reporting `-ENODEV` for it while the stick sits mounted one directory over
would be a false statement.

##### The NAME rule (Peter, 2026-09-08: *"joe user might get scared by some crazy disk name … a name containing illegal possibly even harmful volume name meant to overflow memory"*)

* **Source** — `FatFs::label_raw`: the root directory's `ATTR_VOLUME_ID` entry when the volume has
  one, else the BPB's `BS_VolLab` (formatters write the directory entry and a rename updates only
  that one, so the directory entry wins). Both are **fixed 11-byte fields** and both come back as
  `[u8; 11]`. **No length is ever read from the medium**, so an overflow is impossible by
  construction rather than by check — there is no length to get wrong.
* **Unnamed is a KNOWN VALUE, not an absence** — all-spaces, or the conventional `NO NAME`
  placeholder, mount as `/volumes/Untitled`. **The serial never appears in a path**; it is on the
  witness line, where an operator who wants it will look and a file manager cannot alarm anyone with
  it.
* **Sanitize by WHITELIST** — `A`–`Z`, `a`–`z`, `0`–`9`, space, and the punctuation FAT permits in a
  label (`` ! # $ % & ' ( ) - @ ^ _ ` { } ~ ``). Every other byte becomes `_`: control bytes, `/`,
  `\`, NUL, `:`, `*`, `?`, `"`, `<`, `>`, `|`, and everything ≥ 0x80. Trailing pad (space or NUL) is
  trimmed first, so `UNAOS` does not become `UNAOS______`. `.` is **not** in the charset, so `..`
  sanitizes to `__` and no `.`/`..` special case is written — a guard for it could not fire, and the
  live predicate is asserted instead (leg 3 below).
* **Collisions get a numeric suffix** — `Untitled`, `Untitled 1`, `Untitled 2` (the macOS shape), in
  enumeration order. A suffix is a fact about this machine, not about the card, so it is not an
  alteration.
* **`label_raw=<22 hex>` appears only when a byte was altered.** Its PRESENCE is the signal: an
  honest card's line stays short, a card whose label is trying something shows all 11 bytes,
  un-interpreted.

##### A friend's UnaFS volume

Checked at the declaration site (`unaos/libs/fs/unafs/src/superblock.rs`, `pub struct Superblock`):
the fields are `magic`, `version`, `block_size`, `block_count`, `root_inode`, `catalog_inode` —
**UnaFS carries no volume label**. So there is no name to mount a friend's UnaFS volume under, and
inventing one is what the rule above forbids. It is announced and left alone:
`[vfs] unafs volume on global — unnamed, not mounted ::`. When UnaFS grows a volume name, the same
naming rules apply and this becomes a mount.

The posture is **the source's own**, sampled from the very `FatBackend` that gets mounted —
`rw = !FatBackend::read_only()`, which forwards to `BlockSource::write_veto`:

* `Usb` is **writable** (the Pi's verified BOT WRITE(10) path). Forcing a read-only mount here would
  be a behaviour change on the Pi, so it is not done.
* `SdMmc` is vetoed in every cfg, so the Orin's slot card is read-only **by the veto**, not by
  this mount.
* `Default` is **conditional** on FRGUARD's `default_writable()` — a RUNTIME state, not a property
  of the volume. So there is no fixed `rw=` expectation for a `Default`-sourced mount anywhere, in
  code or in a spec row; the assertion available is consistency *within one call*.

One witness line per mount: `[vfs] volume mounted /volumes/UNAOS-PI source=global rw=yes ::`.
**Nothing on a non-root disk influences root.** VFS-3's separate `/usb` bind in
`shell::vfs_mount_table` is gone — not deleted, absorbed: same volume, same posture, same
present-only condition, under the name the person holding the card gave it, and now a second stick
or the Orin's slot card gets one too.

The middle clause is not a formality. `unafs::MOUNT` is handle-DISCOVERING (UNAFSBIND): it probes
`bind_probe_candidates()` in enum order and `Global` wins outright whenever it holds a volume. On a
machine where two disks carry UnaFS volumes the shared mount may therefore be riding a *different*
disk from the one the kernel booted off, and binding `NativeBackend` at `/` there would root the
system on a medium it did not come from. Building a second live mount to avoid that is exactly what
`unafs::mount_on`'s own doc forbids (a K4 write-coherence hazard). So it is neither: the witness
says `unafs=present-on-other-handle` and `/` falls back to the FAT volume.

### 14.6 The witness, and what it proved

One line, on the first build of the mount table (the result is cached: the walk runs once,
and the table is rebuilt only when a volume changes, `fs/mountcache.rs`, SR10302). Measured on `./arroyo kernel8-test 300`:

```
[vfs] root = boot volume serial=0x8b657eb1 source=global match=/KERNEL8.IMG unafs=present
  matches=1 home=- files=1 aliased=- window_off=0x80000 window_len=4096 file_off=0x0
  candidates=12 disks=global=present usb=absent sdhc=unbuilt tegra-sd=unbuilt ::
```

Fields may be INSERTED, never renamed — the flight scorer parses `serial=`, `source=` and `reason=`.

Mutations, each reverted, establish that the comparison is the thing deciding:

| mutation | result |
|----------|--------|
| flip ONE byte of `KERNEL8.IMG` on the card, inside the window | `NONE reason=kernel-not-found-on-any-volume matches=0` |
| add `DECOY.IMG`, a byte-identical copy, to the same volume | binds, `matches=1 files=2` — one disk is one disk (HOMESOIL; this mutation REFUSED before §14.4 was rewritten) |
| corrupt the MEMORY side (`window_addr() + 1`) and rebuild | `NONE reason=kernel-not-found-on-any-volume`, and `pi4-regression.spec` fell to 121/125 with 15 forbidden hits |

The third is also the proof that the clean 125/125 is not vacuous: the Pi battery genuinely gates on
a bound root.

**What QEMU cannot show, and how it is covered instead.** The `raspi4b` machine models NO PCI bus
(`-device qemu-xhci` ⇒ *"No 'PCI' bus found"*) and the Pi image is built `skip_xhci`, so a SECOND
disk cannot be attached to the leg that exercises the finder end to end — and `test-arm`, which does
have xHCI, never builds a mount table at all. Nor can that machine present a card whose LABEL is
hostile. So those legs are executed at unit level instead of reasoned about: `bootdisk::admit`,
`plan`, `sanitize_label` and `next_volume_point` are pure over their inputs, and a `witness`-gated
`homesoil_selftest` drives them with SYNTHETIC devices and SYNTHETIC label bytes on the real call
path, printing four uncounted lines beside the root witness:

```
:: HOMESOIL: two-disks root_ix=Some(0) matches=2 others=1 point=/volumes/SPARE :: PASS ::
:: HOMESOIL: alias disks=1 aliases=1 root_ix=Some(0) others=0 :: PASS ::
:: HOMESOIL: names UNAOS-PI blank=Untitled noname=Untitled dots=__ evil=______ AB \
   raw=2e2e002f7fff4142202020 points /volumes/Untitled /volumes/Untitled 1 \
   /volumes/UNAOS-PI /volumes/UNAOS-PI 1 :: PASS ::
:: HOMESOIL: posture global=rw usb=rw (rw == !read_only, one sample per source) :: PASS ::
```

Leg 3 is the RED-first one: it feeds the exact byte sequence the amendment names (`..`, NUL, `/`,
DEL, and a byte ≥ 0x80) and asserts on the PRODUCED string that every byte is in the whitelist and
no separator survived — the resolver never sees one. It also asserts the live predicate
`!label_byte_ok(b'.')`, which is what lets `sanitize_label` carry no `.`/`..` case: if the whitelist
ever admits `.`, this fails here rather than in a path resolver. Leg 4 asserts CONSISTENCY WITHIN
ONE CALL and prints what it read — never a fixed expectation per source, for the
`default_writable()` reason in §14.5a.

> ⚠ **The four lines above are the shapes this build emits, NOT a capture.** The `/volumes` rewrite
> landed under the frozen-design rule (one `./arroyo check` gate, no QEMU legs), so `kernel8-test`
> has not been re-run since §14.5a changed. The root-witness capture and the mutation table above it
> are from the `/usb`-era build and remain valid for everything they name except the mount line's
> spelling. Re-running `kernel8-test` and re-quoting these four lines is on the post-metal list.

### 14.7 The seam that is NOT the root key

`drivers::block::BOOT_VOLUME_SERIAL` and its accessors are un-gated for every arch in this arc, and
`fat::locate_boot_volume(serial) -> Option<BlockSource>` is the one arch-neutral lookup over them.
Neither decides anything about `/`. They exist for INSTALL-SELF and FRGUARD, which must know which
volume the loader came off so they can refuse to erase or substitute it. `shell::vfs_mount_table`
deliberately does not call `locate_boot_volume`: a serial the firmware handed over is precisely the
assumption §14.1 exists to avoid making.

### 14.8 SO38 — a no-root survey is an observation, not an answer (X86BIND, 2026-09-15)

`survey()` used to cache whatever its first walk said, root or no root. That is right on a board
whose medium is up before anything asks (the Pi's microSD, the Orin's card) and wrong everywhere
else, because x86 storage arrives asynchronously: xHCI finishes its deferred SCSI bring-up long
after the shell can build a mount table. Measured on q35 — the first `shell::vfs_mount_table()`
runs at serial line 156 with `disks=global=absent usb=absent sdhc=absent`; the USB disk publishes
at line 991. A latched NONE handed every later caller an empty namespace for the rest of the boot.

So only a survey that BOUND a root is cached. A rootless walk goes to `PENDING` with the
present-source fingerprint it was taken under, and the next caller re-walks as soon as that set
changes — the fingerprint is what separates "a disk appeared, ask again" from a per-verb FAT walk
on a machine that has not changed (on QEMU virt, where nothing ever carries this kernel, the
unconditional form would walk under every verb for the whole boot). `[vfs] resurvey n=<k> …`
prints once, only when `k>0`, so a board that binds on the first walk keeps a byte-identical
`[vfs]` block. LEDGER SO38.

**The fix is demand-driven and that is its limit:** it helps only a caller that asks AGAIN after
storage arrives. Nothing on x86 does today.

## 15. NSGEN (LEDGER SR3) — the namespace generation

`MountTable`'s write half advances one arch-neutral counter, `fs::NS_GEN` (`fs/mod.rs`), exactly once
per SUCCEEDED mutation that can change what a directory listing says: `create`, `write`, `truncate`,
`unlink`, `rename`, `remove_dir`. The bump is `fs::ns_bump`, wrapped around the existing
resolve-then-dispatch line at each of those six methods — so it is above the backend dispatch and
every backend, present and future, inherits it without implementing anything; and because it wraps a
`Result` it fires only on `Ok`, so a refusal (`mkdir` onto an existing name, a write to a read-only
volume, a cross-volume `mv`) moves nothing. It is a lock-free `AtomicU64`, `Release` on the bump and
`Acquire` on the read, never reset, and a consumer's only legitimate question about it is "did it
move since I last looked". This is what SR3 was missing: the one consumer that had an invalidation
stamp — Quarry's listing cache (`video/quarry/live.rs::volume_gen`) — was keyed on
`block::usb_publish_gen()` alone, so a USB stick arriving cleared the cache and a `mkdir`, `rmdir`,
`rm`, `mv` or size-changing write did not, on any board (and on x86 the stamp was the literal `0`, so
that cache could never clear at all). `volume_gen` now ADDS the two monotone numbers on aarch64 —
block epoch plus namespace generation — which preserves the USB event through the same function
rather than replacing it, and reads the namespace generation alone on x86, where there is no block
epoch behind this file's arch gate. Wire proof: `:: QUARRYSTAMP: … -> PASS ::`
(`video/quarry/live.rs::stamp_selftest`, `witness`), which drives `MountTable::create`/`write`/
`unlink`/`remove_dir` — the same functions `shell::fs_mkdir` / `fs_rmdir` / `fs_rm` call — and asserts
+1 per mutation, 0 for a listing (on the mock volume AND on the live `vfs_mount_table()`), and 0 for
each of the two refusal shapes. It runs over `vfs::nsgen_mock_table()`'s in-RAM volume rather than the
boot disk deliberately: the claim is about the seam, not the medium, and a live-FAT fixture on x86
would owe a new row in `fs/fat.rs`'s X86 FAT-MUTATOR ROSTER (see `NsMockBackend`'s header).

## 16. FATLFN (2026-09-22, R60) — the FAT create path writes VFAT long names

**The direction.** Peter, R60: a screenshot lands on the Desktop like a Mac's. SCRSHOT-DESKTOP moved
the folder and stopped at the name, because `Screenshot 2026-09-22 at 17.31.02.png` is thirty-six
characters with two spaces and three dots and **every one of those separators is illegal in an 8.3
short name**. That was never a naming preference; it was a missing driver feature, and `fs/fat.rs`
said so in its own source (*"this driver's create path writes 8.3 names only"*).
`docs/dev/OS/08_VIDEO/screenshot.md` §13 wrote the specification. This section is what landed.

### 16.1 The read half is the specification, and it was not touched

PI-FS-3 built the reader: `LfnBuf` (`fs/fat.rs`) accumulates the `0x0F`-attribute component slots
that physically PRECEDE a short entry, requires them **contiguous and descending N..1** with one
shared checksum, validates that checksum against the short entry's 11 name bytes (`lfn_checksum`),
and decodes UTF-16 → UTF-8; `DirEntry::eq_name` then matches EITHER spelling.

The writer is the **pre-image of that reader**. It is not a second reading of the Microsoft spec —
it is written so that `LfnBuf`, unchanged byte for byte, accepts what it produces. That is the whole
correctness argument, and it is why the fixture's read-back goes through the ordinary lookup rather
than through a private parser: a create that writes a run its own reader would reject fails **at the
create**, not later, at whatever opens the file.

### 16.2 The four pieces

| # | piece | function | the thing that could go wrong, and what stops it |
|---|---|---|---|
| 1 | the units | `lfn_units` | it **refuses, it does not repair**. Windows silently strips trailing dots and edge spaces; doing that here would store a name other than the one the caller asked for, and every caller in this tree (`prtscr`'s no-overwrite ladder above all) asks `locate_in_dir` for the name it is about to create and reads `NotFound` as permission. `"a.txt "` is `Unsupported`, loudly, at the create |
| 2 | the alias | `lfn_short_alias` | the `~n` is chosen **by lookup**, never by counting entries or trusting `~1`. The short field is what every component slot's checksum is computed over, so a collision does not merely duplicate a name — it makes one file's run validate against the other's short entry |
| 3 | the run | `free_run_in_dir` + `free_run_or_grow` | `n + 1` **contiguous** free slots, crossing sector and cluster boundaries, because `walk_dir_sectors` enumerates the chain in directory order and a 255-character name needs 21 slots where a 512-byte sector holds 16. Any live slot resets the run. No run → append clusters and re-scan |
| 4 | the order | `write_lfn_run` | component sectors first, the short entry's sector **last** |

**`NAME~1`, worked.** `Screenshot 2026-09-22 at 17.31.02.png` → extension from the LAST dot → `PNG`;
basis from what precedes it, with spaces and embedded dots DROPPED and any byte `to_upper_83` refuses
mapped to `_`, capped at 8 → `SCREENSH` (the cap lands mid-word, which is ordinary); base truncated to
`8 - len("~1")` = 6 → **`SCREEN~1.PNG`**. That is what an 8.3-only reader sees, and the fixture pins it
literally for exactly that reason.

### 16.3 The FAT16 fixed root refuses, and the refusal is the FORMAT's

`free_run_or_grow` returns `NoSpace` immediately when the directory is the FAT16 fixed root, because
that root is a fixed region sized at format time by `BPB_RootEntCnt`, living before the data area,
with no FAT entry of its own and nowhere to grow into. A FAT32 root **is** a cluster chain
(`BPB_RootClus`) and grows like any other directory; a subdirectory on either variant is a chain and
grows. This is the same asymmetry FATGROW documented for the single-slot case, reached by the same
code — `grow_dir_chain`, unchanged.

### 16.4 The crash order, and why an orphan run is the safe residue

The run is written **sector by sector in directory order**, so the sector holding the short entry —
always the run's last slot — is written last. Three states are possible at any instant:

* **nothing written** — the directory is exactly as it was;
* **some component sectors written, the short entry's not** — an **ORPHAN RUN**. `LfnBuf` accumulates
  it and discards it, because the next short entry's checksum cannot match; and when the create was
  appending (the ordinary case) the run sits before the `0x00` terminator, so the walk ends before any
  short entry is reached at all. A reader sees the directory it saw before. The cost is wasted slots;
* **everything written** — the entry exists, complete, with its name.

What **cannot** happen is a short entry with a half-written run — the state that would mislabel a
file — because the short entry is written last and one sector write is atomic at the medium. When the
run and the short entry share one sector (four slots in a sixteen-slot sector is the ordinary
screenshot case) there is a single write and the intermediate state does not exist at all.

### 16.5 The locator was long-name-blind, and that was a live defect

`locate_in_dir_sectors` classified each slot with the bare `classify_dir_slot`, which never attaches
a long name, so **`locate_in_dir(dir, "<a long name>")` answered `NotFound` for an entry `read_dir`
listed under that exact spelling.** The two walkers disagreed about what a directory contains, and
`screenshot.md` §5 asserted a property the locator did not have (*"the lookup goes through the
filesystem because `locate_in_dir` matches on both the 8.3 short name and any long name"*). FATLFN
factored the per-slot sequence out of `scan_dir_sector` into `classify_dir_slot_lfn` and gave both
walkers the one rule. Without this the arc would have been worse than useless: `prtscr` would have
created a duplicate Mac-named file on every capture.

### 16.6 What was NOT here — both halves CLOSED by LFN2 (§16.9, §16.10)

* **DELETE did not reclaim the component slots.** `delete_located` marked the SHORT entry `0xE5` and
  left the run. Safe — an orphan run is discarded on the checksum, and a fresh run's
  `LAST_LONG_ENTRY` slot calls `reset()` — but it wasted slots until the directory was rewritten. A
  real VFAT driver tombstones the run too. **Closed: §16.9.**
* **RENAME did not rewrite the run.** `rename_entry` rewrote the 11-byte short field, changing the
  checksum the preceding run was stamped with, so the long name fell away and the entry read back
  under its new short name; a long NEW name was refused. **Closed: §16.10.**

Both were changes to paths FATLFN did not own; both were ledgered as **rmbp-ledger B173**, and LFN2
(**B182**) closed them.

### 16.7 The fixture

`fat::fatlfn_witness_once`, `witness`-gated, one-shot from `fat::probe_once` — the only pass in
`fs/fat.rs` with a live block device, a task stack and no driver lock held, and the pass the x86
DEFAULT lane reaches. It works inside one scratch subdirectory of the volume root and removes it, so
the root census `probe_once` prints two statements later is byte-for-byte what it was.

Eight legs: the **formatter** (`prtscr::mac_name` on a fixed synthetic moment — the QEMU lane has no
wall clock, so this is the only place the Mac spelling gets exercised at all); the **create** through
the ordinary `create_in_dir`, so the dispatch is part of the claim; the **alias** read off the medium
through `classify_dir_slot`; the **run on disk** (attribute, ordinals, `LAST_LONG_ENTRY`, checksum —
each convicted by name rather than as "the name came back wrong"); **read-after-write on a FRESH
mount**; **the alias resolving to the SAME slot**; the **torn write** (cut after 2 of 3 slots: the
create returns `Io`, no entry appears, and the orphan slots ARE on the medium — the last clause is
what stops a writer that wrote nothing from passing); and **teardown**.

Wire, pinned in `unaos/scripts/specs/x86-default.spec`:

```
:: FAT-LFN: created=Screenshot 2026-09-22 at 17.31.02.png slots=3 alias=SCREEN~1.PNG readback=ok alias_readback=ok checksum=ok torn_k=2 orphans_ignored=ok -> PASS ::
```

`SKIPPED` is also FORBIDden on that lane: it is the correct answer on a read-only medium (the rMBP's
own boot volume) and the wrong one here, and a default leg that starts skipping has lost its writable
volume — which would otherwise read as green.

### 16.8 The host-side read-back — a real VFAT driver reads our bytes

Our reader agreeing with our writer is a closed loop. The decisive evidence is an INDEPENDENT VFAT
implementation, so leg 9 re-creates one long-named file after the teardown and leaves it on the
medium, announcing it on its own line (kept off the pinned verdict so the spec's regex is unchanged):

```
:: FAT-LFN: artifact left on the medium for the HOST-SIDE read-back: /LFNTEST/Screenshot 2026-09-22 at 17.31.02.png (8.3 alias SCREEN~1.PNG) — … ::
```

The default x86 medium is `unaos/builder/usb-boot.img`: MBR at LBA 0, FAT32 in slot 1 at LBA 2048 =
byte offset 1048576. After the run:

```
MTOOLS_SKIP_CHECK=1 mdir -i unaos/builder/usb-boot.img@@1048576 ::/LFNTEST
```

mtools prints the 8.3 alias in its own column and the long name beside it, which is exactly the
double reading this arc has to earn: `SCREEN~1 PNG   0  …  Screenshot 2026-09-22 at 17.31.02.png`.

The residue cannot accumulate: the builder rebuilds `usb-boot.img` from scratch on every
`./arroyo test`, and on a persistent card the fixture's step 0 pre-teardown removes it before
anything is measured — FATGROW's pattern, for FATGROW's reason.

### 16.9 LFN2 (2026-09-23, B182) — DELETE takes the run with the entry

**Which run belongs to an entry.** The one `LfnBuf` would attach to it: the slots IMMEDIATELY
preceding the short entry, attribute `0x0F`, one checksum equal to `lfn_checksum` of the short field,
ordinals 1, 2, 3 … going back, ending at the slot with `LAST_LONG_ENTRY`. `lfn_trail_in_sector` is
that rule run backwards, and it takes a slot only when `LfnBuf::push` would have taken it as THIS
run's component — so it cannot reach into a neighbour's run, which is separated by the neighbour's
own short entry and carries the neighbour's checksum. The checksum is read from the short field
BEFORE that field changes: the only moment it still names the run.

**Where.** In `mark_dir_deleted`, not `delete_located`, because it is the one primitive every unlink
path shares — `delete_located` and `remove_dir` through it, the aarch64 `sys_unlink` deferred free
(the name now, the chain at the last close), and `move_entry`'s retirement of its source. No caller
changed. Three line-neutral edits; the helpers are a tail append (`fs/fat.rs` §LFN2).

**The order — the mirror of §16.4.** Create writes the run first and the short entry last; delete
writes the short entry's sector FIRST (the `0xE5` and every run slot in that same sector, one write)
and the earlier sectors after, nearest first. After the first write the entry is gone, and whatever
of the run still stands is followed by a `0xE5` (`LfnBuf::reset`) — an orphan every reader discards:
wasted slots, the pre-LFN2 state, never a mislabel. The reverse order would expose the file under
its 8.3 alias on a cut — a LIVE short entry whose run is half tombstoned. The invariant both
directions keep: a short entry is live only while its whole run is intact.

**Across a cluster boundary** the sector before a cluster's first sector is the last sector of the
cluster whose FAT entry points here, which the FAT does not index. `fat_predecessor` tries `c - 1`
(one FAT sector: the directory that grew into the next free cluster) and otherwise scans FAT copy 0
in counted runs. It decides where to LOOK, never what is tombstoned — the checksum-and-ordinal trail
does — so a cross-linked FAT cannot redirect it into a stranger's slots. The earlier-sector step is
**best effort**: the delete has already happened, the residue is an orphan, and failing the call
would make `delete_located` skip `free_chain` and leak the whole chain.

**The cost, stated rather than hidden.** The walk has to look at the slot before the short entry
even when the entry turns out to have no run, because a run can sit entirely in the previous sector.
So an entry at slot 0 of a CLUSTER whose predecessor is not `c - 1` pays a scan of FAT copy 0 on its
delete or 8.3 rename, 8.3 entries included — on the default QEMU image that is 977 sectors (the FAT
size `fsck.fat` reports), on a large card several MB. It is paid only at that one slot per cluster;
its wall time on a real card is not measured yet (rmbp-ledger B182, owed).

### 16.10 LFN2 — RENAME rewrites the run, or retires it

* **To an 8.3 name** (`format_83` accepts it): `write_dir_entry_name` writes the new 11-byte field
  where the delete writes `0xE5`, with the same in-sector tombstones and the same earlier-sector
  step. No new run — an 8.3 name has no long form. After the first write the entry answers to its NEW
  name. The same slot reached through a long name (a rename to the entry's own alias) is not a no-op
  any more: it drops the long name. The read-back must resolve under the new name: an old run whose
  checksum happened to equal the new field's would re-attach the OLD long name, and that is reported
  (`Io`), never returned as success.
* **To a long name** (`rename_lfn_in_dir`, dispatched by the same `let…else` FATLFN gave the create
  twins): refused, never repaired, by `lfn_units` — the create path's rule; a new alias from
  `lfn_short_alias` (by lookup, so a new checksum that collides with nothing); then
  * **in place** only when that is ONE sector write — the new run fits in the old run's last slots
    and those, with the short entry, share one sector. The entry keeps its (LBA, offset); unused
    leading old slots are tombstoned after (an orphan prefix by then: the new run is headed by its own
    `LAST_LONG_ENTRY`, which resets the reader);
  * otherwise a **fresh contiguous n+1 run**, FATLFN's allocator (`free_run_or_grow`, growing through
    `grow_dir_chain`) and FATLFN's writer, carrying the OLD short entry whole — attribute, first
    cluster, size, every timestamp — under the new name; then the old entry is retired through
    `mark_dir_deleted` (§16.9's order). A cut between the two leaves the file under BOTH full names
    over one chain (FATMOVE's documented benign duplicate), never under an alias.

  A multi-sector rewrite IN PLACE is not done even when the slot count is unchanged: whichever
  sector went first, a cut would leave the short entry and its run stamped with different checksums,
  and the file listed under its alias. That case takes a fresh run.
* **A fresh run MOVES the entry.** The returned (LBA, offset) is not the one the caller located — the
  `move_entry` shape, with `move_entry`'s caveats. The one caller that keys state by location, the
  aarch64 bus `mv` (owner rows keyed by (LBA, offset), contract "the SAME slot"), refuses a non-8.3
  destination up front through `fat::is_short_name` — the `-EINVAL` it answered before LFN2. The
  shell `mv` (`FatBackend::rename`) resolves by path on every call and takes long names.

### 16.11 The LFN2 fixture, and the host-side read-back

`lfn2_witness`, called once from `fatlfn_witness_once` after its verdict (so it inherits that
witness's latch, mount and write-veto check), works in the `/LFNTEST` directory FATLFN's leg 9 leaves.
The layout is chosen so the deleted run STRADDLES a sector boundary — on the default image's 512-byte
clusters also a cluster boundary — because a run that never crosses one never exercises the walk
back: `.`/`..` at slots 0-1, leg 9's screenshot 2-5, the two rename subjects 6-9 and 10-12, so the
6-slot delete subject lands at 13-18. The relocating rename is sized to take exactly those freed slots
back. Wire, pinned in `unaos/scripts/specs/x86-default.spec`:

```
:: FAT-LFN-DEL: deleted=Deleted - this run crosses a sector boundary on purpose.txt alias=DELETE~1.TXT slots=5 sectors=2 clusters=2 pred=scan tombstoned=6/6 readback=gone alias_gone=ok orphans=0 -> PASS ::
:: FAT-LFN-MV: renamed=Rename me - long to longer.txt => Renamed - a longer long name that needs more slots.txt slots=3=>5 moved=yes readback=ok old_gone=yes chain=kept old_tombstoned=4/4 | in_place=In place A.txt => In place Bb.txt kept_slot=yes | to_83=In place Bb.txt => SHORT.TXT long_name=none:yes run_tombstoned=2/2 | refused=ok orphans=0 -> PASS ::
```

`orphans=` is counted FORWARD through the reader — every live `0x0F` slot minus `lfn_slot_count` of
every long name `read_dir` attaches — so it shares nothing with the walk-back under test, and it is
what a skipped tombstone shows up as. `refused=ok` means `Unsupported` AND the directory's raw slots
byte-identical afterwards. `pred=scan` says the cluster before the one holding the short entry was
found by the FAT scan (the moved file's data clusters sit between the directory's two).

The host reads the same image three independent ways (`MTOOLS_SKIP_CHECK=1 mdir -i
unaos/builder/usb-boot.img@@1048576 ::/LFNTEST`; a stand-alone Python slot census that attaches runs
by the spec's rule, kept beside the branch's evidence; and `fsck.fat -n` on the extracted partition,
whose `Orphaned long file name part` line is dosfstools' own orphan detector). Green: mtools lists
`SCREEN~1 PNG … Screenshot 2026-09-22 at 17.31.02.png`, `SHORT TXT`, and `RENAME~2 TXT 700 … Renamed -
a longer long name that needs more slots.txt` (its bytes `mtype`-identical to what was written), and
none of the four retired names; the census reads `live_lfn_slots=8 attached_lfn_slots=8
ORPHAN_LFN_SLOTS=0 tombstones=6`; fsck prints no orphan line. (`RENAME~2`, not `~1`: when the alias
was minted, the entry being renamed still held `RENAME~1` — the lookup chose around it, as §16.2
says it must.)

Go-red, both reverted with the mutation diff hashed: with the run tombstoning skipped in
`mark_dir_deleted`, `tombstoned=1/6 … orphans=5 FAIL` (and the relocating rename, which retires its
old entry through the same primitive, `old_tombstoned=1/4 … orphans=8 FAIL`), the host census reads
`ORPHAN_LFN_SLOTS=8` and fsck names both orphaned long names; with the rename rewrite skipped (the
pre-LFN2 short-field-only rename), `:: FAT-LFN-MV: VFAT long-name rename (NotFound) FAIL ::` and mdir
lists `RENAME~2 TXT 700` with no long name.
