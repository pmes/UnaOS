// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! QUARRY — UnaOS's file manager. Peter's naming, 2026-08-17: *"Tree on left and start with detailed
//! list view on right."*
//!
//! A kernel-owned compositor window in the CRISPY theme: a **directory tree** of the mounted volumes
//! on the left, a **detailed list** (name · size · modified) of the selected directory on the right,
//! and — because nothing in this tree had one — **scrolling**, implemented here at the only layer
//! that can honestly own it today.
//!
//! ## Why this is a kernel window and not a ring-3 program
//!
//! The ring-3 line (`user-vug`, `user-stat`, `user-pulse`) is where a new app *should* live, and this
//! module is written so that moving it there is a port rather than a rewrite: the whole of the layout,
//! the tree walk, the list model and the scroll arithmetic below are pure functions over a
//! `[`DirEnt`](crate::fs::vfs::DirEnt)` slice and a pixel buffer. Two facts in the tree today make the
//! EL0 version impossible rather than merely harder, and both are measurable rather than matters of
//! taste:
//!
//! 1. **An EL0 window is hard-capped at 128x128 pixels, on both arches.**
//!    `arch::aarch64::boot::FB_WIN_MAX_W`/`H` and `arch::x86_64::memory::FB_WIN_MAX_W`/`H` are both
//!    128, and the x86 side carries a `const` assertion tying them to the 64 KiB window region slot
//!    (`assert!((FB_WIN_MAX_W * FB_WIN_MAX_H * 4) as usize == FB_WIN_SLOT_SIZE)`). `sys_win_create`
//!    rejects anything larger with `-EINVAL`. QUARRYFONT re-derives this from the face actually
//!    drawn rather than from the 8-px cell that used to be here: 128 / [`font::Face::cell_w`] is
//!    **18 columns** at `Face::Body`'s 7-px advance and **14** at `Face::Chrome`'s 9 — the small
//!    panel gains two columns over the old 16 and the large one loses two, and neither reaches one
//!    FAT 8.3 name plus a space, let alone a name column beside a size column beside a date column.
//!    The deliverable is not expressible in that surface, and the arithmetic now says so from the
//!    same accessor the painter uses.
//! 2. **There is no directory syscall.** The VFS mount table is `crate::fs::vfs`, kernel-internal;
//!    the frozen ABI (`una-abi`) has `SYS_OPEN`/`SYS_READ`/`SYS_SEEK`/`SYS_UNLINK`/`SYS_CLOSE` and no
//!    `readdir`/`stat` (34..=39 are unallocated). `SYS_OPEN` itself does not route through the VFS —
//!    it binds `fat::mount()` directly and accepts a bare <=12-byte 8.3 root name. The only listing an
//!    EL0 program can perform today is the midden bus's `BUS_VERB_LS`, which reads the **FAT root**
//!    through `fat::mount()` and therefore bypasses the mount table entirely: precisely the raw-backend
//!    path this arc is forbidden to take, and the `ls`-disagrees-with-`cat` defect VFS-1 (adoption)
//!    was written to delete.
//!
//! So Quarry follows the idiom the tree actually uses for a windowed tool that needs room and kernel
//! data — `video::instgui`'s installer dialog, `video::fbcon::panel_console_window_open`'s console
//! window, `main.rs`'s shell window: a kernel-owned `wm` row over a cached-RAM ARGB8888 surface,
//! presented through the ordinary [`wm::present`] path. Nothing here touches the scan-out.
//! What the ring-3 port needs is named in `docs/dev/OS/05_USER_EXPERIENCE/quarry.md` §7, in the order
//! it must land.
//!
//! ## The VFS seam
//!
//! Every directory read goes through [`crate::shell::vfs_ls_collect`] — the ONE collector VFS-1
//! (adoption) left behind when it deleted the per-volume ones. Quarry therefore inherits, for free and
//! by construction: longest-prefix mount resolution, the VFS-4 `-ENODEV` guard for a reserved-but-
//! unbound volume, the synthesized mount-point rows (`/boot`, `/usb`) below a listed path, and the
//! `.`/`..` filter. It never names a backend, never calls `fat::mount()`, and never calls
//! `unafs::with_unafs()`. The volume list on the left is [`MountTable::prefixes`], read from the same
//! table the collector builds.
//!
//! ## Front-buffer discipline
//!
//! Every pixel lands in [`SURF`]'s heap allocation. Presentation is `wm`'s, through one
//! [`wm::present`] per repaint. This module never touches the framebuffer and never holds the
//! `WRITER` lock across a directory read.
//!
//! ## v2 — the four bench complaints, and what each one actually was
//!
//! Quarry v1 shipped and was driven on the bench. Four defects came back, and none of them was a
//! matter of taste; each had a mechanism, and the mechanism is written down beside its fix.
//!
//! 1. **"FAT contents VERY SLOW to come up."** The listing path re-probes the whole storage stack on
//!    every call. One [`crate::shell::vfs_ls_collect`] is *three* volume probes, not one:
//!    `vfs_mount_table()` itself calls `fat::mount_source(BlockSource::Usb)` to decide whether to
//!    bind `/usb` (honest hot-plug, vfs.md §6), and then `MountTable::stat` and
//!    `MountTable::read_dir` each call `fat::mount_source` again inside `FatBackend` — and
//!    `mount_source` is a full superfloppy → GPT → MBR scan (LBA 0, LBA 1, a BPB sector per
//!    candidate partition) before a single directory sector is read. On top of that v1's model asked
//!    for the SAME directory twice on every navigation: [`Model::expand`] collects a row's children
//!    and [`Model::show`] then collects the identical path again for the list pane. Landing on
//!    `/boot` therefore cost ~4 mount probes and 2 root-directory walks where 1 of each would do.
//!    The fix is [`Model::collect_cached`] — see §Cost below.
//! 2. **"/boot is LISTED TWICE."** Not a rendering bug and not a collector bug: v1 made *every* mount
//!    prefix a tree ROOT (`mt.prefixes()` = `/`, `/boot`, `/usb`) and then expanded `/`, whose
//!    listing carries the same mount points as synthesized child rows. `/boot` was a depth-0 root
//!    AND a depth-1 child of `/`, both naming the same path. [`root_prefixes`] is the fix and it is
//!    a statement about namespaces rather than about FAT: **a mount point claimed by another mount
//!    point is not a root — it is reached through its parent.** `/` claims everything, so on this
//!    machine the tree has exactly one root and the volumes hang under it, which is also what the
//!    one namespace actually looks like.
//! 3. **"double-click on VUG should open the app."** v1 deliberately minted no launch path. v2 has
//!    one, and it is not a new mechanism: [`launch`] reads the image through the same VFS seam and
//!    hands it to `arch::syscall::spawn_user_image_bg` — the exact call the shell's `bg` verb makes.
//!    The double-click needs a timing constant, and none existed anywhere in this tree; see
//!    [`DOUBLE_CLICK_MS`] for the honest derivation.
//! 4. **"where is vug, where is the kernel."** True, and measurable: the native UnaFS root that v1
//!    opened on holds exactly two files (`K3HELLO.TXT`, `K3PAT.BIN` — see `arroyo`'s staging step),
//!    while the card a person means when they say "my card" is `/boot`, with `KERNEL8.IMG`,
//!    `VUG.ELF`, `CONFIG.TXT`, `SRC.TGZ` and the firmware on it. v1 was not hiding anything; it
//!    landed on the emptiest volume in the namespace. [`Model::landing`] fixes that with a rule
//!    stated on the wire rather than a hardcoded `/boot`.
//!
//! ## Cost, measured rather than asserted
//!
//! [`Model::collect_cached`] is the whole SLOW fix and it is deliberately the *smallest* thing that
//! could work: an in-model, path-keyed cache of the seam's own answer, bounded at [`MAX_CACHE`]
//! entries with a FIFO eviction, invalidated on three events and no others —
//!
//!   * **window open** (a fresh [`Model`] has an empty cache — this is the brief's "per open");
//!   * **the `r` key**, the refresh gesture that already existed and already meant "re-read";
//!   * **a volume generation change**, `drivers::block::usb_publish_gen()` — the block layer's own
//!     hot-plug epoch, bumped by every publish and every retraction (PA35's storage race). It is one
//!     relaxed atomic load, so it can be asked on every access; asking `vfs_mount_table()` instead
//!     would cost the very USB probe this cache exists to stop paying.
//!
//! Nothing else is cached: errors are not (a `-ENODEV` volume may arrive), and the mount PREFIX list
//! is re-read only by `reload_roots`. The model counts its own hits, misses and cycles and prints
//! them, so "it is faster now" is a number in the log and not a claim — `[quarry] reads=…` on open
//! and on every refresh.
//!
//! The alternative the brief offered — bounding and paging the directory read — is deliberately NOT
//! taken, and the reason is that it fixes the wrong term. The cost here is per-CALL setup (three
//! volume probes), not per-ENTRY: a 12-entry FAT root and a 2000-entry one pay almost the same
//! mount-scan toll. Paging would divide a term that is already small and leave the dominant one
//! untouched, and it would put a page cursor in a model that ORIN's UnaFS is about to re-back.
//! [`MAX_LIST`] already bounds the entry term and says so on the glass when it bites.

use crate::fs::pathauth::Actor;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

#[allow(unused_imports)] use crate::video::font; // KERNELFONT: the glyph calls moved to `video::text`; kept for the doc links
use crate::video::theme;
use crate::video::wm;
use crate::fs::vfs::{DirEnt, NodeKind, VfsTime};

/// QUARRYOPS (R75) — right-click menu, rename field, copy/paste, delete, new folder, info.
#[path = "ops.rs"]
pub mod ops;
pub use ops::{menu_press, right_press, selftest as ops_selftest};

// ── Identity ────────────────────────────────────────────────────────────────────────────────────

/// Quarry's owner ASID: kernel FURNITURE, in the reserved band, and deliberately neither
/// [`wm::KERNEL_OWNER_CONSOLE`] nor [`wm::KERNEL_OWNER_DESKTOP`] — a `close_owner` sweep aimed at
/// either of those must not reap this window, and vice versa (the CLOSEISO rule). Declared HERE
/// rather than in `wm.rs` on purpose: `wm.rs` is compiled into the knob-off `kernel8.img`, whose
/// byte-identity proof a single added line would break, and [`wm::is_kernel_owner`] already admits
/// the whole `KERNEL_OWNER_BASE ..= +0xFF` band, so no `wm` change is owed for a new tenant of it.
pub const OWNER: u64 = wm::KERNEL_OWNER_BASE + 3;
const _: () = assert!(OWNER != wm::KERNEL_OWNER_CONSOLE && OWNER != wm::KERNEL_OWNER_DESKTOP);

/// The live window id, or [`wm::WIN_NONE`].
static WIN: AtomicU32 = AtomicU32::new(wm::WIN_NONE);

/// QUITLEAK — **closes that went through THIS module's [`close`]**, and the shape of the last one.
///
/// A29's WINID holder registry clears [`WIN`] from inside `wm::close`, so a `Quit` that took a bare
/// `wm::close(win)` leaves [`is_open`] answering `false` and `wm::info` answering `None` — the END
/// STATE of a correct close, reached without this module's teardown ever running. The counter is
/// what separates them: a bypass cannot reach the line that ticks it, so a `Quit` that leaves
/// [`CLOSES`] where it was did not take this module's close at all. That is the same discriminator
/// `pulsewin::CLOSES` gives A30's pulse round, and it is here for the same reason.
static CLOSES: AtomicU32 = AtomicU32::new(0);

/// QUITLEAK — the last close's seal, RE-READ after the whole teardown rather than asserted:
///
/// * bit 0 `model_freed` — [`MODEL`] is `None`, so the `String`s and `Vec`s the tree and the list
///   own are dropped.
/// * bit 1 `surf_released` — [`SURF`] is empty, so the panel-sized surface is no longer published.
///
/// `3` is the only passing value, and it is only MEANINGFUL beside [`CLOSES`]: a `Quit` that took
/// the bare `wm::close` never reaches this store, so the value a fixture then reads is STALE, not a
/// measurement of that close. The fixture therefore requires the counter to have advanced and the
/// seal to read `3`; on the bypass tree it gets `owner_close=false seal=0` — a window gone from the
/// table with the model still allocated and the panel-sized surface still published.
static LAST_SEAL: AtomicU32 = AtomicU32::new(0);

// ── Bounds ──────────────────────────────────────────────────────────────────────────────────────
//
// Every model in this module is capped, because both of its inputs are attacker-shaped in the sense
// that matters here: a directory's entry count is whatever the medium says, and the tree's depth is
// whatever the operator clicks. The caps are the loop bounds, not a tidiness pass.

/// Rows the flattened tree may hold. A deep expand stops adding rather than growing without limit.
const MAX_TREE: usize = 192;
/// Directory entries the list pane will model. A larger directory is truncated and SAYS so on the
/// last row — a silently short listing is a lie about the medium.
const MAX_LIST: usize = 2048;
/// Tree nesting the expander will follow. "At least 2 levels" is the brief; this is the ceiling.
const MAX_DEPTH: usize = 8;
/// Longest path Quarry will build. Longer, and the child is skipped with a row that says so.
const PATH_MAX: usize = 160;
/// Directory listings the model will hold at once. FIFO, so a deep walk evicts the shallow rows it
/// has finished with rather than growing. Sixteen covers a root plus every volume plus a walk down
/// two levels of one of them, which is every gesture the window offers.
const MAX_CACHE: usize = 16;
/// Programs Quarry will hold reaped-pending at once. A launched job's kernel `Proc` row stays
/// claimed after it exits until something polls it, and [`reap_jobs`] is Quarry's poller (the
/// shell's `jobs` verb cannot be: `BG_JOBS` is `shell.rs`-private and that file is compiled into the
/// knob-off image, where an added line is a byte-identity break). This is the ceiling on rows this
/// window can have outstanding; the 9th launch reaps first and then declines out loud.
///
/// ARCH-NEUTRAL (rmbp-7 QUARRY): this is a ceiling on QUARRY'S OWN table, not a property of a chip,
/// and the seam it protects (`arch::syscall::spawn_user_image_bg` / `bg_poll`) exists on both
/// arches. It was gated to aarch64 only because its one reader sat inside the aarch64 half of
/// [`launch`]; the check now lives in the arch-neutral [`run_act`], so the ceiling means the same
/// thing on both arches and the x86 VFS adoption inherits it for free.
const MAX_JOBS: usize = 8;
/// Entries the open-time census prints by name.
const CENSUS_MAX: usize = 12;

/// The double-click window, in milliseconds.
///
/// **Nothing in this tree had one.** There is no double-click anywhere in the kernel, no
/// `DOUBLE_CLICK`/`DBLCLK` constant in any driver or compositor file, and the HID boot-mouse decoder
/// publishes button transitions with no timing attached at all — so this constant is minted here,
/// and the honest thing to do is say what it was chosen against rather than to imply it was
/// inherited. Three facts fixed it:
///
///   * the CLOCK is `arch::ms()`, which on aarch64 is `CNTVCT_EL0 / (CNTFRQ_EL0/1000)` — derived
///     from the free-running counter, NOT from `ticks()`, so it is correct on QEMU raspi4b where the
///     periodic timer IRQ is never delivered and `ticks()` stays frozen at 0 (UVUG-7's measurement).
///     A tick-derived clock would have made every gate here vacuous on the QEMU battery;
///   * the mouse arrives over USB HID at boot-protocol rates, so two deliberate clicks land tens of
///     milliseconds apart at best — a window under ~200 ms would drop real double-clicks on a busy
///     compositor pass;
///   * 400 ms is the interval under which two presses on the SAME row read as one gesture rather
///     than as two decisions. It sits between the classic desktop defaults (macOS ~450 ms, Windows
///     500 ms) and the low end, and it is deliberately on the short side because Quarry's
///     single-click is not inert — it selects — so a too-long window makes a slow re-select feel
///     like an accidental launch.
///
/// The predicate is [`is_double`], which is pure and witnessed, so this number is the only part of
/// the gesture that is a judgement call.
///
/// # QUARRYOPEN (rMBP flight 11, 2026-09-22) — WHICH CLOCK THIS NUMBER IS MEASURED ON
///
/// It is the DRAIN clock, and that is a measured fact rather than a design choice: the only
/// `arch::ms()` this gesture ever reads is the one [`content_press`] takes when the CLICK ROUTER
/// finally runs it, and the router runs one report's worth of work well after the HID down edge.
/// The pointer never hands a press a report timestamp — `press_route(x, y)` takes two coordinates
/// and nothing else, on both arches — so there is no report time available in this file to compare
/// against, and a comment that claimed one would be a claim this module cannot make.
///
/// The lag is not small and it is not constant. Flight 11's capture
/// (`~/unaos-bench/scratch/rmbp-0915/quarryopen-logs/f11.log`, read with `awk index()`) pairs each
/// `:: PTR: [1] press … (down edge)` with the `[quarry] press at …` it produced:
///
/// ```text
/// 844242 -> 844506   264 ms
/// 846053 -> 846253   200 ms
/// 850723 -> 851023   300 ms
/// ```
///
/// …while `[ptrinstall] installs=… lag_max_ms=678` on the same flight (and `744` later in it) is the
/// channel's own worst case. So what [`is_double`] actually tests is
/// `Δreport + (lag₂ − lag₁)`, and the jitter term is bounded by nothing this window controls. With a
/// 400 ms window a REAL double-click — two presses ~180 ms apart at the trackpad — is dropped the
/// moment the two drains differ by more than ~220 ms, which flight 11 shows is an ordinary
/// afternoon on this board (a 100 ms spread across three consecutive presses).
///
/// **500 ms**, therefore: the gesture's own ~180 ms plus the ~100 ms of drain spread this board was
/// measured at, with the rest of the slack spent on the fact that the operator's hand and the
/// kernel's clock are separated by a queue. It is exactly Windows' classic default, so it is also
/// not a number an operator's fingers have to learn. It is still the SHORT side of the trade the
/// third bullet above describes — Quarry's single press selects, and a window wide enough to absorb
/// `lag_max_ms` in full (678 ms) would turn a deliberate re-select into an accidental launch.
///
/// THE REAL FIX IS A REPORT STAMP, and it is not this file's to make: it needs a press timestamp
/// carried through `press_route`, which lives in `arch/x86_64/syscall.rs` and
/// `arch/aarch64/syscall.rs` — the x86 click router is another lane's and the aarch64 one is the
/// knob-off `kernel8.img`'s byte-identity file. `quarry.md` §7.1 states the seam that would retire
/// this paragraph; until it exists, this number absorbs the queue.
const DOUBLE_CLICK_MS: u64 = 500;

// ── Geometry ────────────────────────────────────────────────────────────────────────────────────

/// Inner padding inside a pane, in source pixels.
#[allow(non_snake_case)] #[inline] fn PAD() -> usize { crate::ui::px(4) } // UIMETRICS (B372): Quarry is a NATIVE window — its geometry is physical px at the dpi scale
/// QUARRYFONT — **the disclosure marker's unit, and no longer a glyph's.** It was the raw `font8x8`
/// cell that every character was block-replicated out of; the text now comes from the shared
/// anti-aliased face ([`font::Face`]) whose advance and cell height are its own, and this constant
/// survives only as the ORNAMENT grid the triangle is drawn on — see [`Geom::mark_w`].
const BASE_CELL: usize = 8;
/// Scrollbar gutter width — [`theme::SCROLLBAR_WIDTH`], the role that has existed since the theme
/// table landed and has never had a consumer. Quarry is the first.
#[allow(non_snake_case)] #[inline] fn SBW() -> usize { theme::SCROLLBAR_WIDTH() }

/// Smallest content surface Quarry will accept. Below this the two panes cannot both carry a usable
/// column set and the honest answer is to decline rather than to draw an unreadable window.
#[allow(non_snake_case)] #[inline] fn FLOOR_W() -> usize { crate::ui::px(320) }
#[allow(non_snake_case)] #[inline] fn FLOOR_H() -> usize { crate::ui::px(200) }
/// Largest content surface. A file manager does not need the whole 1920x1200 bench panel, and a
/// bounded surface bounds the repaint cost the scroll path pays (see §Cost in the module doc's
/// companion, `quarry.md` §5).
#[allow(non_snake_case)] #[inline] fn CEIL_W() -> usize { crate::ui::px(1152) }
#[allow(non_snake_case)] #[inline] fn CEIL_H() -> usize { crate::ui::px(720) }

/// The resolved surface geometry for this boot's panel.
#[derive(Clone, Copy)]
struct Geom {
    /// Content width/height in source pixels.
    w: usize,
    h: usize,
    /// Integer ORNAMENT scale — the disclosure triangle's unit and the row's vertical padding.
    /// QUARRYFONT: it is no longer a glyph replication factor. Block-replicating a 1-bit cell
    /// multiplies the staircase tread and adds no information (fonts.md §2), so the glyphs left
    /// `font8x8` for [`face`](Self::face) and `ts` kept only the work it was always right for.
    ts: usize,
    /// QUARRYFONT — which shared atlas the text draws from, resolved once in [`geometry`] from the
    /// panel. This is fonts.md §6.2's end state: the panel predicate that used to pick a
    /// replication factor now picks a FACE, which is the only thing about it that was ever a
    /// legibility decision.
    face: crate::video::text::Face,
}

impl Geom {
    /// Glyph ADVANCE — the horizontal unit. The face's own, not a cell guess: a 16 px mono Noto
    /// advances 7 px because that is the width its side bearings give it, where a doubled 8x8 cell
    /// was square. Every column count, indent and clip in this module is this number.
    #[inline]
    fn cell_w(&self) -> usize {
        self.face.cell_w()
    }
    /// Glyph CELL HEIGHT — the vertical unit, including the face's own line-gap padding.
    #[inline]
    fn cell_h(&self) -> usize {
        self.face.cell_h()
    }
    /// The disclosure marker's full width, and the tree's indent step. Both triangle forms span
    /// `2 * (4 * ts)` by construction ([`disclosure`]), so this is the one number that keeps the
    /// painter's marker, the indent ladder and [`content_press`]'s toggle region in step — it used
    /// to be `cell()`, back when a glyph cell and the ornament grid were the same 8x8 square.
    #[inline]
    fn mark_w(&self) -> usize {
        BASE_CELL * self.ts
    }
    #[inline]
    fn row_h(&self) -> usize {
        self.cell_h() + 2 * self.ts
    }
    /// The path bar across the top of the surface.
    #[inline]
    fn bar_h(&self) -> usize {
        2 * (self.row_h() + 2 * self.ts) // QUARRY3 (B413): the toolbar row over the path bar (`toolbar::layout`)
    }
    /// Tree pane width. 5/16 of the surface, floored at ten columns and capped at half — so the list
    /// pane, which carries three columns, is never squeezed by the one that carries one.
    #[inline]
    fn tree_w(&self) -> usize {
        let want = self.w * 5 / 16;
        let lo = (10 * self.cell_w() + 2 * PAD() + SBW()).min(self.w / 2);
        want.clamp(lo, self.w / 2)
    }
    /// `(x, y, w, h)` of the tree pane, in source pixels.
    #[inline]
    fn tree_pane(&self) -> Rect {
        Rect { x: 0, y: self.bar_h() + sidebar::h(self), w: self.tree_w(), h: self.h - self.bar_h() - sidebar::h(self) } // QUARRY3 (B413): the sidebar (Favorites, Locations) sits above the tree
    }
    /// `(x, y, w, h)` of the list pane. One pixel of divider sits between the two.
    #[inline]
    fn list_pane(&self) -> Rect {
        let tw = self.tree_w();
        Rect { x: tw + 1, y: self.bar_h(), w: self.w - tw - 1, h: self.h - self.bar_h() }
    }
}

/// A rectangle in source-surface pixels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Rect {
    #[inline]
    fn contains(&self, x: usize, y: usize) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    /// The pane's interior — inside the 1 px keyline.
    #[inline]
    fn inner(&self) -> Rect {
        Rect { x: self.x + 1, y: self.y + 1, w: self.w.saturating_sub(2), h: self.h.saturating_sub(2) }
    }
}

/// Resolve the surface geometry for a panel, or `None` when the panel cannot host the floor.
///
/// Pure, total, and the single source of the numbers the painter and the router both read — the
/// crispywire law `dock::Layout` states: one geometry accessor, never a second copy of the arithmetic
/// to drift out of step.
fn geometry(pw: usize, ph: usize) -> Option<Geom> {
    // QUARRYFONT — the panel predicate is UNCHANGED in what it asks and CHANGED in what it answers.
    // It was "how many times do I replicate each 1-bit pixel"; it is now "which of the two rasters of
    // the one face does this panel want", which is the same legibility question with an answer that
    // carries information instead of multiplying a staircase. `ts` survives beside it as the
    // ORNAMENT scale — the triangle's unit and the rows' vertical padding — because that is the one
    // job a replication factor was always right for.
    // UIMETRICS (B372): the predicate reads the LOGICAL panel (the CSS-px desktop the dpi scale gives) and the
    // answers are physical — the ornament unit at the scale, the faces the dpi-sized ones (Body -> Grid).
    let lpw = crate::video::metrics::to_logical(pw);
    let ts = crate::ui::px(if lpw >= 1280 { 2 } else { 1 });
    let face = crate::video::metrics::native_face(if lpw >= 1280 { crate::video::text::Face::Chrome } else { crate::video::text::Face::Body });
    let (cell_w, cell_h) = (face.cell_w(), face.cell_h());
    // Leave the chrome room. `wm` draws the title strip above the content and a border around it, and
    // a window whose OUTER box does not fit is a window the tiler will fight.
    let avail_w = pw.saturating_sub(2 * wm::BORDER());
    let avail_h = ph.saturating_sub(wm::TITLE_H() + 2 * wm::BORDER());
    // THE TWO AXES ROUND SEPARATELY, and that is the whole of what the face split costs here: the
    // surface still holds a whole number of glyph cells, but a glyph cell is no longer square.
    let w = (pw * 3 / 5).min(CEIL_W()).min(avail_w) / cell_w * cell_w;
    let h = (ph * 3 / 5).min(CEIL_H()).min(avail_h) / cell_h * cell_h;
    if w < FLOOR_W() || h < FLOOR_H() {
        return None;
    }
    Some(Geom { w, h, ts, face })
}

// ── The model ───────────────────────────────────────────────────────────────────────────────────

/// One flattened row of the left-hand tree.
struct TreeRow {
    /// Absolute VFS path this row names.
    path: String,
    /// Display name (the last component; a mount prefix shows as itself).
    name: String,
    /// Nesting level; roots are 0.
    depth: usize,
    /// Whether this row's children are currently spliced in below it.
    expanded: bool,
}

/// Which pane the keyboard is driving.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pane {
    Tree,
    List,
}

/// One cached directory read — the seam's exact answer for one path, nothing derived.
struct CacheEnt {
    path: String,
    is_dir: bool,
    rows: Vec<DirEnt>, err: Option<String>, // RELISTREAD (B853): a NEGATIVE entry — the off-lock read's failure (`livedir::read_paths` only), generation-stamped like every entry
}

/// What a press or an Enter decided, carried OUT of the model lock before it is acted on.
///
/// This exists because of the one thing a file manager does that a list widget does not: it starts
/// programs. `spawn_user_image_bg` reserves a `Proc` row, maps an address-space slot and calls
/// `spawn_user_slot` — it takes the scheduler's locks and it may run the child on another core
/// before it returns. Doing that with Quarry's `MODEL` spinlock held would put a repaint-path lock
/// underneath the scheduler for no reason at all. So the router decides, drops the lock, and only
/// then acts.
enum Act {
    /// Nothing to do outside the lock (a selection, a scroll, a navigation — all already applied).
    None,
    /// FILETYPE (B307): open `path` (of type `mime`) with opener `opener` — performed outside the
    /// lock by [`openers::open`], the ONE dispatch. Replaces the per-extension variants (`Launch`,
    /// `Text`, `Play`, `View`) the deleted if-chain produced.
    Open { opener: String, path: String, mime: String },
    /// A double-click on something nothing opens: its type has opener `none`, or its opener is not
    /// compiled into this build (`why` = `" in this build"`). Census, no action.
    NoOpener { path: String, mime: String, why: &'static str },
}

/// QUARRYHOVER (B647): what the pointer is over, resolved by [`hover_at`] through the same rects the press
/// reads. The painters draw the kit's hover wash on it ([`hover_wash`]); a change repaints once.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Hover {
    None,
    /// A tree-pane row (model index).
    Tree(usize),
    /// A list-pane row (model index; the List view only).
    List(usize),
    /// A sidebar row (`sidebar::rows` index; never a header).
    Side(usize),
    /// A toolbar control: 0 back, 1 forward, 2 List, 3 Icons, 4 Columns, 5 the search field.
    Tool(u8),
}

struct Model {
    geom: Geom,
    /// QUARRYHOVER (B647): the hovered row / control, from the desktop service pass ([`hover_poll`]).
    hover: Hover,
    tree: Vec<TreeRow>,
    tree_sel: usize,
    tree_scroll: usize,
    /// The directory the list pane is showing.
    cwd: String,
    list: Vec<DirEnt>,
    /// True when the medium had more entries than [`MAX_LIST`] and the model is a prefix of them.
    list_truncated: bool,
    list_sel: usize,
    list_scroll: usize,
    focus: Pane,
    /// The last collector error, shown in the list pane instead of rows.
    err: Option<String>,
    /// Every mount prefix, as of the last `reload_roots`. Held so the landing rule and the tree can
    /// both read it without paying a second `vfs_mount_table()` (and therefore a second USB probe).
    mounts: Vec<String>,
    /// The directory cache — see the module doc's §Cost.
    cache: Vec<CacheEnt>,
    /// The volume generation `cache` was filled against.
    cache_gen: u64,
    /// Cache misses (real seam reads), hits, and the cycles the misses cost. Printed, not asserted.
    reads: usize,
    hits: usize,
    read_cycles: u64,
    /// The previous press, for [`is_double`]. `click_ms == 0` means "none this session".
    click_ms: u64,
    click_row: usize,
    click_pane: Pane,
    /// The last activation's one-line result, shown in the path bar. This is the only feedback an
    /// operator gets for a launch — there is no console in this window — so it is not optional.
    status: Option<String>,
}

static MODEL: crate::sync::Mutex<Option<Model>> = crate::sync::Mutex::new(None);

/// The surface. A heap allocation sized from the live panel rather than a `[u32; W * H]` static,
/// because the two panels this must serve differ by 7.5x in area (QEMU raspi4b 640x480, the bench Pi
/// 1920x1200) and a static large enough for the second is `.bss` the first pays for and never uses.
/// `try_reserve_exact` + a DECLINE line is the `video::fbcon::panel_console_window_open` idiom.
///
/// INVARIANT: once [`open`] has published it, the `Vec` is at its final length and never grows, so the
/// address `wm` holds stays valid for the window's whole life. [`close`] drops it only after
/// `wm::close` has removed the row.
static SURF: crate::sync::Mutex<Vec<u32>> = crate::sync::Mutex::new(Vec::new()); // SMALLFIX4 (SECREVIEW F6): ARGB8888 WORDS, so the `[u32]` view needs no cast and no alignment promise the allocator never made

/// Repaint sequence — the wire's proof that a scroll or a navigation actually redrew, and the number
/// `quarry.md` §5's cost note is counted against.
static PAINTS: AtomicUsize = AtomicUsize::new(0);

// ── The VFS seam ────────────────────────────────────────────────────────────────────────────────
//
// QUARRYX86: **nothing in this section mentions an arch any more, and the three bodies below are the
// aarch64 ones.** What stood here was a banner headed "its one arch gate" over three
// `cfg(target_arch = "aarch64")` functions, each with an x86 twin that answered NOTHING — `collect`
// an `Err`, `mount_prefixes` a `Vec::new()`, `volume_gen` (before SR3) a literal `0`. The banner's
// premise was that `fs/vfs.rs` gates `NativeBackend` and `FatBackend` to aarch64 (vfs.md §12.4,
// "x86 is unchanged by design … that arch has no mount table to route through"), so there was no
// table on x86 to ask.
//
// THAT PREMISE DIED A RELEASE AGO AND THE TWINS OUTLIVED IT. VFSROUTE (orin 17) made
// `shell::vfs_mount_table` arch-neutral — `shell.rs:7191` carries no `cfg` on the function, and its
// x86 arm binds the program source at `/`, `/boot` and `/apps` — and vfs.md §13.3 ("x86 has a
// namespace now") superseded the §12.4 these comments cited. `shell::vfs_ls_collect` (shell.rs:1864)
// is arch-neutral for the same reason, and `video/facet.rs:970` has been calling the table from x86
// code all along.
//
// The cost was MEASURED, not inferred: VIDSMALL's SR3 capture (3291384b) prints `live_mounts=3` and
// `[quarry] open volumes mounts=[] roots=[] tree-rows=0` in the SAME run. The rMBP's file manager was
// empty by construction, beside a mount table with three volumes in it, because Quarry asked these
// twins instead of the table. R16 (no board-named twins) and LAWS §3 ONE OS: a mounted filesystem is
// listable because it implements the backend trait, whatever the board — so there is one body each.
// Fixture: [`vol_selftest`] (`:: QUARRYVOL: … ::`).

/// Collect one directory through the VFS seam. `Ok((true, rows))` for a directory.
///
/// ARCH-NEUTRAL (QUARRYX86). This is the SAME call the shell's `ls` makes, so Quarry and the shell
/// cannot disagree about what a directory holds — including the synthesized mount-point rows
/// `vfs_ls_collect` adds for every prefix bound strictly below `path`, which is where `/boot` and
/// `/apps` enter the tree under `/`. The x86 twin this replaces returned
/// `Err("no VFS mount table on this arch yet (vfs.md 12.4)")`; [`Model::expand`] turned that into an
/// empty child list, so the root row could never grow one, and [`Model::new`]'s landing rule saw no
/// candidates and stayed on `/`.
fn collect(path: &str) -> Result<(bool, Vec<DirEnt>), String> {
    collect_or(path).map_err(|e| e.1)
}

/// Why a folder gave no rows. `Busy` and `Disk` (its own error) say nothing about the folder: it is asked again.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Miss {
    Busy,
    Disk,
    Not,
}

/// [`collect`], and what kind of refusal it is.
#[allow(clippy::type_complexity)]
fn collect_or(path: &str) -> Result<(bool, Vec<DirEnt>), (Miss, String)> {
    columns::io_note(); // QUARRYIO (B660): every directory read Quarry makes passes here — the witness counts where it ran
    // VOLUMES (B366) M2: Peter's layout — the boot partition under Volumes only, and only its EFI tree.
    // QUARRYPRINCIPAL C3 (SR10298): as the person at the glass. A name in a folder that they may not read is not shown; a
    // folder they may not read says so.
    let shown = |why: &str| crate::fs::pathauth::says(&pathauth_core::NOT_LISTED, &leaf(path), why);
    let a = crate::fs::pathauth::Actor::person().map_err(|w| (Miss::Not, shown(w.clause())))?;
    crate::shell::vfs_ls_collect_as(&a, path)
        .map(|(d, rows)| (d, if d { crate::fs::volumes::view(path, rows, crate::fs::volumes::boot_alias_bound()) } else { rows }))
        .map_err(|(e, s)| match e {
            Some(e @ crate::fs::vfs::VfsError::Denied) => (Miss::Not, shown(a.why(path, &e))),
            Some(e) if crate::fs::vfs::is_busy(&e) => (Miss::Busy, s),
            Some(e) if crate::fs::vfs::is_disk(&e) && crate::fs::removable::departed_name(path).is_none() => (Miss::Disk, s),
            _ => (Miss::Not, s),
        })
}

/// Every mount prefix, sorted. NOT the tree's roots — see [`root_prefixes`], which is the fix for
/// the duplicate `/boot`.
///
/// This is the one call that costs a `vfs_mount_table()`, and therefore a USB probe, so the model
/// makes it exactly once per `reload_roots` and remembers the answer in `Model::mounts`.
///
/// ARCH-NEUTRAL (QUARRYX86), and it needed NO new accessor: [`crate::fs::vfs::MountTable::prefixes`]
/// already existed, already `pub`, and is already what `vfs_ls_collect` and `vfs_read_target` ask.
/// **No new lock and no lock discipline to inherit** — `vfs_mount_table()` BUILDS a fresh owned
/// table per call and returns it by value, so the prefixes are read off a local that nothing else
/// can see; that is the discipline every other reader keeps (`shell.rs`'s verbs, `video/facet.rs`),
/// and it is why this stays safe to call from an input band.
///
/// The aarch64 body this replaces IS this body — it had no behaviour beyond the listing, so nothing
/// was folded in and nothing was lost. In particular the USB / `/volumes` mounts are not bound here:
/// `fs::bootdisk::bind` binds them inside `vfs_mount_table`'s own aarch64 arm (HOMESOIL, orin 22),
/// so they arrive as ordinary prefixes and aarch64's list is unchanged. The x86 body was
/// `Vec::new()`, which made `reload_roots` clear the tree and push nothing.
fn mount_prefixes() -> Vec<String> {
    let mt = crate::shell::vfs_mount_table();
    let mut v: Vec<String> = mt.prefixes().iter().map(|p| String::from(*p)).collect();
    v.sort();
    v
}

/// [`Model::collect_cached`]'s invalidation stamp: the block layer's hot-plug epoch **plus the VFS
/// namespace generation** ([`crate::fs::NS_GEN`]).
///
/// # SR3 — what this used to be, and why one of the two facts was not enough
///
/// This was `usb_publish_gen()` and nothing else, and the doc that stood here said the number was
/// "not FAT-specific and not namespace-specific". The second half was FALSE in the direction that
/// mattered: `USB_PUBLISH_GEN` is advanced only inside `drivers/block.rs`'s `publish_usb_geometry`,
/// reached from the xHCI mass-storage arrival — so a USB stick arriving invalidated the cache and a
/// `mkdir`, `rmdir`, `rm`, `mv` or a size-changing write did NOT, on any board. RMDIR (LEDGER SO18)
/// landed `rmdir` on the native volume the same week, which is a directory that can now VANISH while
/// Quarry keeps listing it. `register_sd` (Pi) and `register_tegra_sd` (Orin) advance that counter
/// zero times, so a card event never invalidated it either; and on x86 this function was a literal
/// `0`, which means the cache could never invalidate at all for the life of a `Model`.
///
/// # The shape of the fix: two monotone numbers, added
///
/// The block epoch answers "the set of block devices changed"; `fs::NS_GEN` answers "a name appeared,
/// vanished or changed size under some mount" (`fs/mod.rs`, advanced by `MountTable`'s write half —
/// arch-neutral, in `fs/`, never in a driver). Both are monotone and neither is ever reset, so their
/// sum is monotone and MOVES IF AND ONLY IF EITHER MOVES. That is the whole invalidation predicate
/// `collect_cached` needs, and it is why the USB half is preserved by addition rather than replaced:
/// a stick arrival still advances this stamp, through the same function, exactly as before.
///
/// Still two `Acquire` loads of an `AtomicU64` and no lock, so it is still safe to ask on every cache
/// access and on an input band — re-reading the MOUNT TABLE to detect the same events would cost the
/// full USB volume probe this cache exists to stop paying.
///
/// # QUARRYX86 — the third twin, and why it goes with the other two
///
/// SR3 left this function split, with the x86 arm reading `fs::ns_gen()` alone and a comment saying
/// `usb_publish_gen` was "NOT added here because the block-layer epoch stays behind the arch gate
/// this file has always carried (see the module's 'one arch gate' note)". That note is the banner
/// QUARRYX86 deleted, so the stated reason no longer exists — and it was never a HARDWARE reason,
/// which LAWS §3 requires of a `target_arch` in experience-layer code. `usb_publish_gen`
/// (`drivers/block.rs:937`) carries no `cfg` and `drivers::block` is compiled on both arches; only
/// the two `publish_usb_geometry` bodies are split, and both of them advance the counter. So x86 now
/// reads the same sum, which is strictly MORE invalidation than it had: a stick published on the
/// rMBP clears Quarry's listing cache, as it always did on the Pi.
fn volume_gen() -> u64 {
    // QUARRYPRINCIPAL C3 (SR10298): plus the login generation: a listing kept from one person is never shown to the next.
    livedir::as_of().unwrap_or_else(|| hard_gen().wrapping_add(crate::fs::ns_gen()))
}

/// The part of [`volume_gen`] over which nothing read before may be shown: a volume came or went, or another person signed in.
fn hard_gen() -> u64 {
    crate::drivers::block::usb_publish_gen().wrapping_add(crate::fs::pathauth::session_gen() as u64)
}

// ── The duplicate-root rule (pure) ──────────────────────────────────────────────────────────────

/// Does mount prefix `q` claim path `p`? The resolver's boundary rule, restated here as a pure
/// function because `MountTable`'s copy is private and this needs to be witnessed on both arches:
/// `/usb` claims `/usb` and `/usb/...` but never `/usbfoo`, and the bare root claims everything.
fn prefix_claims(q: &str, p: &str) -> bool {
    if q == "/" {
        return p.starts_with('/');
    }
    if !p.starts_with(q) {
        return false;
    }
    p.len() == q.len() || p.as_bytes()[q.len()] == b'/'
}

/// **The `/boot`-listed-twice fix.** Reduce a mount prefix list to the prefixes that are genuinely
/// ROOTS of the tree — those not claimed by some OTHER prefix in the same list.
///
/// v1 made every prefix a depth-0 row and then expanded `/`, whose listing carries `/boot` and `/usb`
/// as synthesized mount-point rows (`shell::vfs_ls_collect`'s "mount points immediately below
/// `path`" arm). So `/boot` was a root AND a child of the root — one path, two rows, which is what
/// the bench saw. Dropping the row would have been the wrong repair: the CHILD row is the correct
/// one, because it is where the path actually lives in the one namespace and it is what a person
/// means by "inside my machine". So the ROOT row goes, and the rule that removes it is a statement
/// about namespaces rather than about this machine's three volumes:
///
/// > A mount point claimed by another mount point is not a root; it is reached through its parent.
///
/// On a table carrying `/` it leaves exactly `["/"]`, which is also the honest shape of a single
/// namespace. On a table with NO root mount (an arch that has not adopted the VFS, or a future
/// namespace assembled from peers) it leaves every unclaimed prefix, so the tree still has roots and
/// nothing is hidden. It is order-independent and idempotent, both witnessed.
fn root_prefixes(all: &[String]) -> Vec<String> {
    all.iter()
        .filter(|p| !all.iter().any(|q| q.as_str() != p.as_str() && prefix_claims(q, p)))
        .cloned()
        .collect()
}

/// Drop rows that repeat a name already present, keeping the first. The collector already dedupes
/// its synthesized mount rows against the backend's own entries, so this is belt-and-braces at the
/// PRESENTATION layer — and it is the layer that must hold when a future backend surfaces a name
/// twice for a reason of its own. Stable, so the sort order above it survives.
fn dedupe_by_name(rows: &mut Vec<DirEnt>) {
    let mut seen: Vec<String> = Vec::new();
    rows.retain(|e| {
        if seen.iter().any(|n| *n == e.name) {
            false
        } else {
            seen.push(e.name.clone());
            true
        }
    });
}

// ── Launchability, and the double-click predicate (pure) ────────────────────────────────────────

/// Is `name` a program THIS kernel's loader can be asked to run?
///
/// `.ELF` and `.BIN`, case-insensitively — the two shapes `spawn_user_image_bg` accepts (a validated
/// ELF64, or a flat blob bounded to one code page), and exactly the two the packaging text tells the
/// operator to `bg`. The extension is a ROUTING hint and nothing more: every real check —
/// ELF magic, `EI_CLASS`, `e_machine`, segment bounds, the 16 KiB window — is the loader's, and
/// [`launch`] reports whatever it says. A `.ELF` that is not one is refused with the loader's own
/// words, not with a guess made here.
fn is_executable(name: &str) -> bool {
    // FILETYPE (B307): the PAINT hint only (the row glyph, read per frame, so no sniff), and it asks
    // the one extension table rather than carrying a chain of its own. Routing is by type.
    use crate::fs::filetype as ft;
    matches!(ft::by_extension(name), Some(ft::UNAOS_ELF) | Some(ft::UNAOS_BIN))
}

/// FILETYPE (B307) — **what kind of thing this type is**, as the short wire token the QUARRYOPEN
/// witness has always printed (`elf` · `bin` · `png` · `wav` · `text` · `unknown`). A LABEL derived
/// from the type, never a routing input. Pure.
fn kind_token(mime: &str) -> &'static str {
    use crate::fs::filetype as ft;
    match mime {
        ft::UNAOS_ELF => "elf",
        ft::UNAOS_BIN => "bin",
        ft::LINUX_ELF => "linux",
        ft::IMAGE_PNG => "png",
        ft::AUDIO_WAV => "wav",
        ft::APP_JSON => "json", // QUARRY2 (B336)
        ft::IMAGE_GIF => "gif", // QUARRY2 (B336)
        ft::IMAGE_JPEG => "jpeg", // OPENERS (B379)
        ft::IMAGE_BMP => "bmp", // OPENERS (B379)
        ft::IMAGE_WEBP => "webp", // OPENERS (B379)
        ft::IMAGE_QOI => "qoi", // OPENERS (B379)
        ft::IMAGE_SVG => "svg", // SMALLFIX2 (B391)
        m if m.starts_with("audio/") => "audio", // OPENERS (B379)
        m if m.starts_with("video/") => "video", // OPENERS (B379)
        m if m.starts_with("text/") => "text",
        _ => "unknown",
    }
}

/// FILETYPE (B307) — the TYPE and OPENER for `path`: `filetype::type_of` then `assoc::opener_for`, the
/// same two calls [`Model::activate_row`] makes, so the label, the handler and the act cannot drift.
fn route(path: &str) -> Result<(String, String), &'static str> {
    let a = Actor::person().map_err(|w| w.clause())?;
    let (mime, _) = a.type_of(path).map_err(|e| a.why(path, &e))?;
    let (opener, _) = a.opener_for(path, &mime).map_err(|e| a.why(path, &e))?;
    Ok((mime, opener))
}

/// QUARRYOPEN — the kind token for `path`, derived from its type (the witness's leg-1 label).
#[cfg(feature = "witness")]
fn open_kind(path: &str) -> &'static str {
    kind_token(&route(path).unwrap_or_default().0)
}

/// QUARRYOPEN — **who would open this path**, as one wire token (`launch` `facet` `play` `textedit`
/// `fileview` `linux` a program path, or `none`): the same two calls `activate_row` takes, through
/// [`openers::effective`]. [`open_selftest`]'s leg 1 drives every name through BOTH and fails on any
/// disagreement; `tests filetype` asks this function too.
pub fn open_handler_path(path: &str) -> String {
    let (_, opener) = route(path).unwrap_or_default();
    openers::effective(&opener, path)
}

/// QUARRYOPEN — **the outcome tail for an ACTIVATION**, shared by the pointer's witness
/// ([`press_witness`]) and the keyboard's ([`key_route`]'s Enter arm).
///
/// One function because the two gestures are one decision: `activate_row` is literally the body
/// both reach, and a double-press and an Enter that described the same `Act` with different words
/// would put the operator back where flight 11 left them — reading a wire that does not say what
/// the glass did. `None` means "this act is not an activation"; the caller then uses its own
/// model-diff words (`cd` / `select` / `miss`).
fn act_tail(act: &Act) -> Option<String> {
    match act {
        Act::None => None,
        Act::Open { opener, path, mime } => {
            Some(alloc::format!("open kind={} handler={}", kind_token(mime), openers::effective(opener, path)))
        }
        // The press SELECTED, because that is all that happened on the glass — and then it says why
        // nothing else did, naming the TYPE (FILETYPE): `no opener for application/octet-stream`.
        Act::NoOpener { mime, why, .. } => Some(alloc::format!("select (no opener for {}{})", mime, why)),
    }
}

/// Two presses are one double-click iff they hit the SAME row of the SAME pane inside
/// [`DOUBLE_CLICK_MS`].
///
/// `prev == 0` means "no previous press this session" and can never open the window — which is not
/// pedantry: `arch::ms()` legitimately answers 0 before the timebase is up (and on any board whose
/// `CNTFRQ_EL0` reads 0, where `ms()` returns 0 forever by construction). Without this guard every
/// pair of clicks on such a machine would be a double-click, and the FIRST click of a boot would
/// launch whatever it landed on. `now == 0` is refused for the same reason, from the other side.
fn is_double(prev_ms: u64, now_ms: u64, prev_row: usize, row: usize, same_pane: bool) -> bool {
    prev_ms != 0
        && now_ms != 0
        && same_pane
        && prev_row == row
        && now_ms >= prev_ms
        && now_ms - prev_ms <= DOUBLE_CLICK_MS
}

// ── Path arithmetic (pure) ──────────────────────────────────────────────────────────────────────

/// Join a directory path and a child name into an absolute VFS path. Purely lexical, exactly like the
/// resolver: the mount table decides which volume the result lands on, never this function.
fn join(base: &str, name: &str) -> String {
    if base.ends_with('/') {
        alloc::format!("{}{}", base, name)
    } else {
        alloc::format!("{}/{}", base, name)
    }
}

/// The parent of an absolute path. `/` is its own parent — there is nothing above the root of the one
/// namespace, and walking off the top of it is not a thing an operator can be allowed to do.
fn parent(path: &str) -> String {
    match path.rfind('/') {
        None | Some(0) => String::from("/"),
        Some(i) => String::from(&path[..i]),
    }
}

/// The display name for a path: its last component, or the path itself for the root.
fn leaf(path: &str) -> String {
    if path == "/" {
        return String::from("/");
    }
    String::from(path.rsplit('/').next().unwrap_or(path))
}

// ── Scroll arithmetic (pure) — the part of "scrolling" that did not exist ──────────────────────
//
// Nothing in the window/present stack carries a content offset: `wm::WindowInfo` has no scroll field,
// `FrameBuffer::scroll_up` is a whole-surface memmove with no syscall and no rect, and
// `theme::SCROLL_TRACK`/`SCROLL_THUMB` are two colours no scrollbar has ever consumed. So Quarry owns
// its scroll completely: an integer row offset, a clamp, and a full pane redraw at the new offset.
// That is the whole mechanism, and the cost is stated rather than hidden — see `quarry.md` §5.
//
// QSCROLL: the fourth item of that list — "the HID boot-mouse decoder discards the wheel byte before
// the ABI ever sees it" — was true when this was written and is not any more. The WHEEL arc landed the
// byte, `pal::Event::Wheel(i8)` and the routing; [`wheel_next`] below and [`wheel_scroll`] are the
// consumer, and they feed these same three functions rather than a second offset of their own.

/// The largest first-visible row for a list of `len` rows in a `visible`-row viewport.
#[inline]
fn scroll_max(len: usize, visible: usize) -> usize {
    len.saturating_sub(visible)
}

/// Clamp `scroll` so the viewport is full where it can be and `sel` is inside it.
///
/// Two properties, both asserted by the witness: the offset never exceeds [`scroll_max`] (so the
/// viewport never shows blank rows below a short list), and the selection is always on screen (so the
/// keyboard cannot drive a cursor the operator cannot see).
fn scroll_follow(scroll: usize, sel: usize, len: usize, visible: usize) -> usize {
    if visible == 0 || len == 0 {
        return 0;
    }
    let mut s = scroll.min(scroll_max(len, visible));
    if sel < s {
        s = sel;
    } else if sel >= s + visible {
        s = sel + 1 - visible;
    }
    s.min(scroll_max(len, visible))
}

/// QSCROLL — rows one wheel detent moves a viewport.
///
/// Three, and the number is a RATIO to the two gestures that already existed rather than a taste.
/// The scrollbar track pages by a whole viewport (`tvis`/`lvis` — 26 rows on QEMU's panel, 33 on the
/// bench's) and `Up`/`Down` moves exactly one; a wheel that did either would be a duplicate of a
/// gesture the operator already has. Three rows is the smallest step that is unmistakably a SCROLL
/// rather than a cursor nudge, it is a tenth of a viewport on both panels, and a full flick of a
/// boot-protocol mouse (the drain hands us at most ±127 detents in one report) still lands on the
/// clamp rather than overshooting into arithmetic this module does not do.
const WHEEL_ROWS: usize = 3;

/// QSCROLL — the wheel's whole arithmetic: apply `detents` to a row offset and clamp.
///
/// **Positive `detents` = the wheel turned AWAY from the operator = the content moves DOWN = the
/// offset moves UP, toward row 0.** That is the platform-conventional direction and it is the same
/// sign convention `user-vug`'s `wheel_zoom` reads (WHEELZOOM: positive = away = zoom in), decoded
/// from the same `pal::Event::Wheel(i8)` the same HID byte produces — so the two consumers in this
/// tree cannot disagree about which way a hand turned.
///
/// Total, and saturating on both ends: `scroll_max` is the floor's twin, `0` is the floor. Overflow
/// is not reachable — `detents` is an `i8` widened to `i32` and `WHEEL_ROWS` is 3, so the step is at
/// most 384 rows — but it is written saturating anyway, because the alternative is a guard that has
/// to be re-argued every time the drain's shape changes.
///
/// SCROLLPANES (B777): the arithmetic is wm's one model ([`rows_step`]); this keeps QSCROLL's numbers and sign.
#[inline]
fn wheel_next(scroll: usize, smax: usize, detents: i32) -> usize {
    rows_step(scroll, smax, -(detents as isize).saturating_mul(WHEEL_ROWS as isize))
}

// ── Model transitions ───────────────────────────────────────────────────────────────────────────

/// Sort key for the list pane: directories first, then case-sensitive name. The VFS collector sorts by
/// name alone (that is `ls`'s contract); a FILE MANAGER groups, which is a presentation decision and
/// belongs here rather than in the shared collector.
fn list_sort(rows: &mut [DirEnt]) {
    rows.sort_by(|a, b| {
        let ad = matches!(a.kind, NodeKind::Dir);
        let bd = matches!(b.kind, NodeKind::Dir);
        bd.cmp(&ad).then_with(|| a.name.cmp(&b.name))
    });
}

impl Model {
    fn new(geom: Geom) -> Self {
        let mut m = Model {
            geom,
            hover: Hover::None,
            tree: Vec::new(),
            tree_sel: 0,
            tree_scroll: 0,
            cwd: String::from("/"),
            list: Vec::new(),
            list_truncated: false,
            list_sel: 0,
            list_scroll: 0,
            focus: Pane::Tree,
            err: None,
            mounts: Vec::new(),
            cache: Vec::new(),
            cache_gen: volume_gen(),
            reads: 0,
            hits: 0,
            read_cycles: 0,
            click_ms: 0,
            click_row: 0,
            click_pane: Pane::List,
            status: None,
        };
        m.reload_roots();
        if m.tree.is_empty() {
            m.err = Some(String::from("no volumes mounted"));
            return m;
        }
        // Expand the root, so the operator sees two levels without a gesture — the brief's
        // "expandable, at least 2 levels", demonstrated at open rather than promised. With the
        // duplicate-root rule in place the volumes ARE that second level.
        m.expand(0);
        let root = m.tree[0].path.clone();
        // …then land where the content is. Every probe the rule makes is cached, so the directory it
        // chooses is already in hand when `show` asks for it.
        let land = m.landing(&root);
        if land != root {
            if let Some(i) = m.tree.iter().position(|r| r.path == land) {
                m.tree_sel = i;
                m.expand(i);
            }
        }
        m.show(&land);
        m
    }

    /// Rebuild the root rows from the mount table. Called at open and on refresh, so a stick plugged
    /// after Quarry opened enters the tree on the next `r` — the honest hot-plug posture vfs.md §6
    /// gives the table itself, inherited rather than re-invented.
    ///
    /// The roots are [`root_prefixes`] of the mount list, NOT the mount list — that is the
    /// duplicate-`/boot` fix, and the reason it lives here rather than in the painter is that the
    /// duplicate was a MODEL fact: two rows existed, both real, both naming one path.
    fn reload_roots(&mut self) {
        let keep = self.tree.get(self.tree_sel).map(|r| r.path.clone());
        self.tree.clear();
        self.mounts = mount_prefixes();
        for p in root_prefixes(&self.mounts) {
            self.tree.push(TreeRow { name: leaf(&p), path: p, depth: 0, expanded: false });
        }
        self.tree_sel = keep
            .and_then(|k| self.tree.iter().position(|r| r.path == k))
            .unwrap_or(0);
        self.tree_scroll = 0;
    }

    /// Collect one directory through the seam, **once**.
    ///
    /// The SLOW fix. See the module doc's §Cost for what a miss actually costs and why the
    /// invalidation set is exactly three events. Errors are returned but never cached: a
    /// `-ENODEV` volume is a state that ends when the operator plugs the stick in, and a cache that
    /// remembered it would need a fourth invalidation event to forget it.
    fn collect_cached(&mut self, path: &str) -> Result<(bool, Vec<DirEnt>), String> {
        let now_gen = volume_gen();
        if now_gen != self.cache_gen {
            self.cache.clear();
            self.cache_gen = now_gen;
        }
        if let Some(e) = self.cache.iter().find(|e| e.path == path) { // QUARRYPRINCIPAL C3: one login's rows ([`volume_gen`] counts the login generation)
            self.hits += 1;
            return match &e.err { Some(x) => Err(x.clone()), None => Ok((e.is_dir, e.rows.clone())) }; // RELISTREAD (B853): a negative entry answers its error with no read
        }
        let t0 = crate::arch::now_cycles();
        let out = collect(path);
        self.read_cycles = self
            .read_cycles
            .saturating_add(crate::arch::now_cycles().saturating_sub(t0));
        self.reads += 1;
        if let Ok((is_dir, rows)) = &out {
            self.cache_put(
                now_gen,
                CacheEnt {
                    path: String::from(path),
                    is_dir: *is_dir,
                    rows: rows.clone(), err: None, // RELISTREAD (B853): only the off-lock read caches an error
                },
            );
        }
        out
    }

    /// Forget every cached listing. The `r` gesture's other half — `reload_roots` re-reads the mount
    /// table, this re-reads the media.
    fn invalidate(&mut self) {
        self.cache.clear();
        self.cache_gen = volume_gen();
    }

    /// QUARRY-LAND — **the "where is vug, where is the kernel" fix.** Choose the directory to open
    /// on, given the namespace root.
    ///
    /// > Open on the root; unless one of the root's immediate mount points carries strictly more
    /// > plain FILES than the root does, in which case open on the richest of them.
    ///
    /// The measurement that motivates it is in `arroyo`'s own staging step: the native UnaFS volume
    /// this machine mounts at `/` is built with exactly two files on it (`K3HELLO.TXT`, `K3PAT.BIN`),
    /// while `/boot` is the boot card — `KERNEL8.IMG`, `VUG.ELF`, `CONFIG.TXT`, `SRC.TGZ` and the
    /// firmware. v1 opened on `/`, saw two files, and was correctly called dumb. It was not hiding
    /// the kernel's own files from the owner; it had simply landed on the emptiest volume there was.
    ///
    /// The rule names no volume, no filesystem and no extension, which is the requirement ORIN's
    /// UnaFS imposes: when the native volume is the one carrying the system, the same rule lands on
    /// `/` and this function's behaviour inverts without a line changing. It is bounded by the mount
    /// count (three today) and one level deep by construction; every probe goes through
    /// [`collect_cached`], so the listing it selects is already in hand for `show` and the tree — the
    /// rule's marginal cost on this machine is ONE directory read, of a volume the operator is about
    /// to be looking at.
    ///
    /// A tie keeps the root. "Strictly more" is doing real work there: it makes the root the default
    /// and the descent the exception, so a machine whose namespace has content at the top is never
    /// dragged down into a volume by a coin flip.
    fn landing(&mut self, root: &str) -> String {
        fn files(rows: &[DirEnt]) -> usize {
            rows.iter().filter(|e| !matches!(e.kind, NodeKind::Dir)).count()
        }
        let mut best_n = match self.collect_cached(root) {
            Ok((true, rows)) => files(&rows),
            // The root is unreadable or is not a directory: there is nothing to compare against and
            // nothing to be clever about. Land on it and let `show` report whatever it reports.
            _ => return String::from(root),
        };
        let mut best = String::from(root);
        for p in self.mounts.clone() {
            if p == root || parent(&p) != root {
                continue;
            }
            if let Ok((true, rows)) = self.collect_cached(&p) {
                let n = files(&rows);
                if n > best_n {
                    best_n = n;
                    best = p;
                }
            }
        }
        best
    }

    /// Rows immediately below `i` that belong to its subtree.
    fn subtree_len(&self, i: usize) -> usize {
        let d = self.tree[i].depth;
        let mut n = 0usize;
        while i + 1 + n < self.tree.len() && self.tree[i + 1 + n].depth > d {
            n += 1;
        }
        n
    }

    /// Splice `i`'s DIRECTORY children in below it. A leaf, a failed read, or a full tree simply marks
    /// the row expanded with nothing under it — an expander that silently does nothing is worse than
    /// one that visibly opens onto an empty level.
    fn expand(&mut self, i: usize) {
        if i >= self.tree.len() || self.tree[i].expanded {
            return;
        }
        let depth = self.tree[i].depth;
        self.tree[i].expanded = true;
        if depth + 1 > MAX_DEPTH {
            return;
        }
        if livedir::expand_defer(self, i) { return; } let path = self.tree[i].path.clone(); // EXPANDREAD (B841): under the router's Door a COLD row is deferred — open onto an empty level, read off MODEL on the service pass (livedir.rs tail)
        let kids: Vec<TreeRow> = match self.collect_cached(&path) {
            Ok((true, rows)) => rows
                .into_iter()
                .filter(|e| matches!(e.kind, NodeKind::Dir))
                .filter_map(|e| {
                    let p = join(&path, &e.name);
                    if p.len() > PATH_MAX {
                        None
                    } else {
                        Some(TreeRow { name: e.name, path: p, depth: depth + 1, expanded: false })
                    }
                })
                // Never splice a path the tree already carries. [`root_prefixes`] removed the way
                // this happened in v1 (a mount point that was both a root and a child of the root);
                // this is the same invariant asserted at the SPLICE, so no future source of tree
                // rows can reintroduce a duplicate path without tripping over it here.
                .filter(|k| !self.tree.iter().any(|r| r.path == k.path))
                .collect(),
            _ => Vec::new(),
        };
        // The cap is enforced against the WHOLE tree, not per level: an operator expanding six
        // 200-entry directories must not be able to grow this Vec without bound.
        let room = MAX_TREE.saturating_sub(self.tree.len());
        let n = kids.len().min(room);
        for (k, row) in kids.into_iter().take(n).enumerate() {
            self.tree.insert(i + 1 + k, row);
        }
    }

    /// Drop `i`'s spliced subtree.
    fn collapse(&mut self, i: usize) {
        if i >= self.tree.len() || !self.tree[i].expanded {
            return;
        }
        let n = self.subtree_len(i);
        self.tree.drain(i + 1..i + 1 + n);
        self.tree[i].expanded = false;
        // The selection follows the rows, and the three cases are distinct. A selection INSIDE the
        // drained subtree has nowhere to be but the row that closed over it; a selection BELOW the
        // subtree is still on the same node and must shift up by what was removed; a selection at or
        // above `i` never moved. Collapsing `i` while a later SIBLING is selected must not drag the
        // highlight backwards onto `i` — which is exactly what a bare `sel > i` test does.
        if self.tree_sel > i && self.tree_sel <= i + n {
            self.tree_sel = i;
        } else if self.tree_sel > i + n {
            self.tree_sel -= n;
        }
    }

    /// Point the list pane at `path`, through the seam.
    fn show(&mut self, path: &str) {
        self.cwd = String::from(path);
        self.list_sel = 0;
        self.list_scroll = 0;
        self.list_truncated = false;
        // Through the cache, which is what collapses v1's two reads per navigation into one: the
        // tree's `expand` and this call ask for the SAME path on every descent.
        match self.collect_cached(path) {
            Ok((true, mut rows)) => {
                self.list_truncated = rows.len() > MAX_LIST;
                rows.truncate(MAX_LIST);
                list_sort(&mut rows);
                dedupe_by_name(&mut rows);
                self.list = rows;
                self.err = None;
            }
            Ok((false, rows)) => {
                // The collector's "you named a file" answer. Show the one row rather than an error —
                // it is the DOS idiom the shell keeps and it is more useful than a refusal.
                self.list = rows;
                self.err = None;
            }
            Err(e) => {
                self.list.clear();
                // UNPLUG (B703): a folder on a removable volume that LEFT is marked in place, not walked away
                // from — `Removed: <name>` in the list pane, and the next click on the window closes it.
                let marked = crate::fs::removable::departed_name(path).map(|n| alloc::format!("{}{}", REMOVED, n));
                if marked.is_some() && marked != self.err {
                    serial_println!("[quarry] removed mark cwd={} {}", path, marked.as_deref().unwrap_or(""));
                }
                self.err = Some(marked.unwrap_or(e));
            }
        }
        toolbar::after_show(self); columns::after_show(self); // QUARRY3 (B413): history + sidebar refresh, then QUARRY2 (B336): the TYPE/ORIGIN facts and the sort, derived from the listing just read
    }

    /// Navigate the list pane into `path` AND reveal it in the tree when the tree already carries it,
    /// so the two panes never disagree about where the operator is.
    fn navigate(&mut self, path: &str) {
        if livedir::nav_defer(self, path) { return; } self.show(path); // NAVREAD (B834): under the router's Door a COLD path is deferred — read off MODEL on the service pass (livedir.rs tail), the path bar says `opening <leaf>`
        if let Some(i) = self.tree.iter().position(|r| r.path == path) {
            self.tree_sel = i;
        }
    }

    /// Rows the tree viewport can show.
    fn tree_visible(&self) -> usize {
        let inner = self.geom.tree_pane().inner();
        inner.h / self.geom.row_h()
    }

    /// Rows the list viewport can show — one fewer than the pane holds, because the column header is
    /// not part of the scrolled content.
    fn list_visible(&self) -> usize {
        let inner = self.geom.list_pane().inner();
        (inner.h / self.geom.row_h()).saturating_sub(1)
    }

    /// Re-clamp both offsets after any model change. One place, so no transition can forget.
    fn settle(&mut self) {
        if self.tree_sel >= self.tree.len() {
            self.tree_sel = self.tree.len().saturating_sub(1);
        }
        if self.list_sel >= self.list.len() {
            self.list_sel = self.list.len().saturating_sub(1);
        }
        self.tree_scroll =
            scroll_follow(self.tree_scroll, self.tree_sel, self.tree.len(), self.tree_visible());
        self.list_scroll =
            scroll_follow(self.list_scroll, self.list_sel, self.list.len(), self.list_visible());
    }

    /// **Open list row `i`** — the one decision behind both the double-click and Enter.
    ///
    /// A DIRECTORY is entered, exactly as v1's Enter did (revealing it on the left first, so the two
    /// panes never disagree). A LAUNCHABLE file becomes an [`Act::Open`] for the caller to run
    /// outside the lock. Anything else becomes an [`Act::NoOpener`] — honestly, and with a census
    /// line, because "nothing happened" and "nothing CAN happen yet" are different facts and only
    /// one of them is a bug. FILETYPE (B307): a file opens BY TYPE through `fs::filetype` +
    /// `fs::assoc` + [`openers`]; the extension table is one fallback leg of the type, not the router.
    fn activate_row(&mut self, i: usize) -> Act {
        let Some(e) = self.list.get(i) else {
            return Act::None;
        };
        let name = e.name.clone();
        let is_dir = matches!(e.kind, NodeKind::Dir);
        let cwd = self.cwd.clone();
        let p = join(&cwd, &name);
        if p.len() > PATH_MAX {
            self.status = Some(alloc::format!("path too long: {}", name));
            return Act::None;
        }
        if is_dir {
            if let Some(t) = self.tree.iter().position(|r| r.path == cwd) {
                if !self.tree[t].expanded {
                    self.expand(t);
                }
            }
            self.status = None;
            self.focus = Pane::List;
            self.navigate(&p);
            Act::None
        } else {
            // FILETYPE (B307): OPEN BY TYPE. The type (attribute → sniff → extension table →
            // unknown), then the opener (the file's `una:preferred` → `/system/filetypes/<type>` →
            // the first registrant, FILETYPES B423), then ONE act that `openers::open` performs outside the lock. The
            // per-extension if-chain that stood here is deleted, not kept beside it; a dotless file
            // is whatever its bytes say.
            // QUARRYPRINCIPAL C5 (SR10298): what the file is, asked as the person
            let (mime, opener) = match route(&p) {
                Ok(t) => t,
                Err(why) => {
                    self.status = Some(crate::fs::pathauth::says(&pathauth_core::NOT_OPENED, &name, why));
                    return Act::None;
                }
            };
            openers::act(opener, p, mime)
        }
    }
}

// ── Launching, and who reaps what it started ────────────────────────────────────────────────────
//
// The spawn seam is `arch::syscall::spawn_user_image_bg` — the SAME call the shell's `bg` verb
// makes, with the same bounds, the same console-cap endowment and the same DETACHED posture. Quarry
// mints no loader, no second image-reading path and no policy of its own: the image is read through
// the VFS mount table (never `fat::mount()` — this arc's standing law), the loader does every real
// check, and its refusal is what the operator is shown.

/// One program this window started.
///
/// ARCH-NEUTRAL (rmbp-7 QUARRY). This row was gated to aarch64 on the premise that "the arch that
/// cannot spawn cannot have a job to track" — but that premise was wrong about the seam: x86 has
/// `arch::syscall::spawn_user_image_bg` and `bg_poll` with the same signatures (see
/// `arch/x86_64/syscall.rs`), so the SPAWN half is not what is missing. What is missing on x86 is
/// the VFS mount table that resolves a path to bytes, which is one cross-file gate in `fs/vfs.rs`
/// / `shell.rs` (vfs.md §12.4) and is not this file's to close. Keeping the table, the ceiling and
/// the reaper arch-neutral means the day that gate lifts, only [`launch`]'s body changes.
struct Job {
    pid: u64,
    asid: u64,
    name: String,
}

/// The jobs Quarry has outstanding. Small, bounded, and Quarry's OWN — see [`MAX_JOBS`] for why it
/// cannot be the shell's table. Arch-neutral for the reason stated on [`Job`].
static JOBS: crate::sync::Mutex<Vec<Job>> = crate::sync::Mutex::new(Vec::new());

/// Poll every outstanding job and free the kernel rows of the ones that have finished.
///
/// `bg_poll(pid, reap = true)` is the same reaper the shell's `jobs` verb runs, so a Quarry-launched
/// program's row is released by exactly the mechanism a `bg`-launched one's is. Called on every
/// input gesture and every [`service`] pass, which is often enough that the [`MAX_JOBS`] ceiling is
/// a bound on CONCURRENT programs rather than on launches per boot.
///
/// ARCH-NEUTRAL (rmbp-7 QUARRY): this was an aarch64 body plus an x86 no-op stub. `bg_poll` is
/// `pub` on both arches with the same signature, so the reaper is the SAME code on both — an x86
/// table that is empty today simply reaps nothing, and no stub has to be kept in step with the
/// real one.
///
/// ⚠ **"ARCH-NEUTRAL" WAS THE WRONG AXIS — THERE ARE THREE STATES, NOT TWO (rmbp-7 QUARRY2).**
/// `arch::syscall` is not a property of the *arch*; it is a property of the **EL0 layer**. On x86 the
/// module is unconditional (`arch/x86_64/mod.rs:11`), but `arch/aarch64/mod.rs:47` gates
/// `pub mod syscall;` behind `any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0")` — the rings, the
/// process table and `bg_poll` all belong to that layer. So an aarch64 build carrying
/// `desktop_firmware` (this window's own gate) with NEITHER of those two features named a module that
/// does not exist, and this function failed E0432/E0433 at the `use` and at the `bg_poll` call. No
/// coverage leg reached the combination: `arm-pi` always carries `baremetal`, `arm-tegra-desk` always
/// carries `tegra_el0`, and the third polarity was named nowhere — which is how it shipped. The same
/// defect, from the same premise, was fixed one file over in [`super::super::dock`]'s focus seam
/// (`ba3e9b62`); this is that fix's shape applied to Quarry's spawn seam.
///
/// The ringless arm below is a genuine no-op rather than a placeholder, and the reason is a
/// *measurable* property of this file rather than an assumption: [`JOBS`] has exactly ONE push site
/// — the one inside the EL0 [`launch`] — and that body is not compiled in a ringless build. The table
/// is therefore provably empty, and "poll every outstanding job" over an empty table is precisely
/// nothing. Nothing is silently swallowed: the launch that would have filled it refuses out loud,
/// with a reason, in the arm below.
#[cfg(any(
    target_arch = "x86_64",
    all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0"))
))]
fn reap_jobs() {
    use crate::arch::syscall::BgPoll;
    let mut jobs = JOBS.lock();
    let mut i = 0;
    while i < jobs.len() {
        let verdict = match crate::arch::syscall::bg_poll(jobs[i].pid, true) {
            BgPoll::Running => {
                i += 1;
                continue;
            }
            BgPoll::Exited(st) => alloc::format!("exited status={}", st),
            BgPoll::Faulted => String::from("faulted (contained)"),
            // CLOSE-CLEAN — closed by the operator via a window's close box. Once the one
            // genuinely per-arch line in this function: the x86 `BgPoll` had no `Closed` variant,
            // so this arm was `cfg`-gated to aarch64. The x86 enum now carries the variant (shape
            // parity), so the arm is unconditional; on x86 it is unreachable-by-value today (the
            // x86 close box kills through `bg_kill`, which reaps the row itself, so a closed job
            // polls `Gone` — see the variant's doc in `arch/x86_64/syscall.rs`), and the aarch64
            // verdict text is unchanged.
            BgPoll::Closed => String::from("closed by its window"),
            BgPoll::Gone => String::from("gone (already reaped)"),
        };
        let j = jobs.remove(i);
        serial_println!("[quarry] reaped pid={} asid={} name={} — {}", j.pid, j.asid, j.name, verdict);
    }
}

/// The ringless counterpart of [`reap_jobs`] — an aarch64 desktop build with no EL0 layer, hence no
/// `arch::syscall` and no `bg_poll` to poll with.
///
/// Empty by proof, not by convenience: see the gated twin's doc comment. [`JOBS`]'s sole `push` lives
/// in the EL0 [`launch`], which this configuration does not compile, so the table this would iterate
/// cannot be non-empty. Kept as a real function rather than folded into its callers' `cfg`s because
/// it has FIVE call sites (the ceiling pre-check, the post-launch pass, and three service/gesture
/// passes) and gating each of them would put the same conjunct in five places to drift out of step.
#[cfg(not(any(
    target_arch = "x86_64",
    all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0"))
)))]
fn reap_jobs() {}

/// Read `path` through the VFS seam and spawn it detached. Returns the one line the path bar shows.
///
/// Every gate here is the one `shell::read_el0_image` applies, in the same order and with the same
/// vocabulary, because they are answering the same question about the same kind of file — a
/// directory, an empty file and an oversize file each get their errno-tagged refusal rather than a
/// loader error the operator cannot act on. The ELF pre-checks sharpen the message only; the kernel
/// loader re-validates from scratch either way.
///
/// It does NOT go through `shell::read_el0_image` itself, and that is a deliberate bound rather than
/// an oversight: that function takes a `&mut Console` and prints into it, and it lives in `shell.rs`
/// — a file compiled into the knob-off `kernel8.img`, where splitting out a console-free core would
/// ADD lines and break the byte-identity proof (PARITY.md §5.3). The shared thing is the seam that
/// matters — the mount table for the read, `spawn_user_image_bg` for the spawn — not the printing.
///
/// QUARRYLAUNCH: **ONE BODY, BOTH ARCHES — and it used to be two.** The x86 arm that stood after it
/// was the FOURTH shim on the dead `vfs.md` §12.4 citation. QUARRYX86 (`d69fcffd`) collapsed the
/// other three (`collect`, `mount_prefixes`, `volume_gen`) and named this one as the remainder. It
/// printed `[quarry] launch DECLINE path=… reason=no-vfs-on-this-arch (vfs.md 12.4)` and handed that
/// sentence back to the path bar, on the premise "x86 has no VFS mount table". That premise is dead
/// and was measured dead: VFSROUTE (orin 17) made `shell::vfs_mount_table` arch-neutral, vfs.md §13.3
/// ("x86 has a namespace now") superseded §12.4, and the SAME BOOT that printed the DECLINE printed
/// `[quarry] open volumes mounts=["/", "/apps", "/boot"] roots=["/"] tree-rows=7` with a census
/// listing the `APPS/` tree — so the path the operator double-clicks RESOLVES on x86.
///
/// The spawn half was never what was missing, and this file said so itself: the rmbp-7 QUARRY note on
/// [`reap_jobs`] reads "x86 has `arch::syscall::spawn_user_image_bg` and `bg_poll` with the same
/// signatures … What is missing on x86 is the mount table". `arch/x86_64/syscall.rs:16937` is that
/// function, with this body's exact signature, and `video/desktop_uefi.rs:858` already drives it
/// through the same `wm::app_name_arm(wm::owner_of_launch(…), path)` seam this body uses. So the shim
/// is deleted and x86 takes this body, exactly as the three listing shims took theirs.
///
/// **The two things that stay `cfg`-split, and why they are hardware facts and not a board twin.**
/// They are `shell::read_el0_image`'s two splits, copied with their reason rather than re-argued —
/// that function is this tree's other launcher and carries the same pair for the same cause. The size
/// ceiling is THE RING-3 WINDOW EACH ARCH MAPS (`uslots::USER_REGION_SIZE` on aarch64, the JETSON-EL0
/// facade over `boot.rs` / `mmu_tegra_el0.rs`; `arch::syscall::user_window_size()` on x86), and the
/// expected `e_machine` is THE INSTRUCTION SET THE CPU DECODES (183 = EM_AARCH64, 62 = EM_X86_64).
/// Both are properties of the chip, which is precisely the stated hardware reason LAWS §3 demands of
/// a `target_arch` in experience-layer code — and the loader re-validates both from scratch either
/// way, so these pre-checks only sharpen the operator's error text. Everything else is one body: the
/// stat, the directory / empty / oversize refusals, the read, the ELF pre-check, the spawn, the
/// window name, the job row, and every witness line.
///
/// ⚠ **THE DISPATCH IS STILL THREE-WAY, NOT TWO-WAY (rmbp-7 QUARRY2)** — but the third arm is the
/// RINGLESS one, not a board twin. This body needs BOTH halves of the seam — a user-window size for
/// the ceiling and `arch::syscall::spawn_user_image_bg` for the spawn — and `arch/aarch64/mod.rs`
/// gates both modules behind
/// `any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0")`, because the user address space and the
/// process table belong to the EL0 layer rather than to the chip. `target_arch = "aarch64"` alone
/// therefore over-claimed: it named this body for a ringless `desktop_firmware` build that has
/// neither module, and it failed E0433 at the ceiling and again at the spawn call. The aarch64
/// conjunct here is those modules' own gate, VERBATIM, so `arm-pi` and every tegra-EL0 leg emit
/// exactly the code they emitted before; the arm below is the configuration that used to land here
/// and could not compile, and it is now the ONLY `cfg` arm left — its `REFUSED reason=no-el0-layer`
/// is a real fact about a build with no rings. Keep the aarch64 half of this predicate identical to
/// `arch/aarch64/mod.rs`'s gate on `pub mod syscall;` / `pub mod uslots` — a narrower copy silently
/// stops Quarry launching on a board that HAS an EL0 layer, and a wider one is the E0433 back again.
/// The WHOLE predicate is [`reap_jobs`]'s, character for character, and that is not a coincidence to
/// be tidied away: the two functions are the two halves of one job table, and a build that can poll
/// it is exactly a build that can launch into it.
///
/// Fixture: [`launch_selftest`] (`:: QUARRYLAUNCH: … ::`), which drives this seam on both arches.
#[cfg(any(
    target_arch = "x86_64",
    all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0"))
))]
/// `file`: the argument handed to the program (`argv = [path, file]`), where the arch's spawn takes one.
fn launch(path: &str, file: Option<&str>) -> String {
    let _ = file; // the knob-off spawn takes no argument
    use crate::fs::vfs::{NodeKind as NK, VfsError};
    fn why(e: VfsError) -> String {
        match e {
            VfsError::NoSuchVolume => String::from("no such volume"),
            VfsError::NoSuchPath => String::from("no such file (-ENOENT)"),
            VfsError::NotADirectory => String::from("not a directory (-ENOTDIR)"),
            VfsError::IsADirectory => String::from("is a directory (-EISDIR)"),
            VfsError::Denied => String::from("permission denied (-EACCES)"),
            VfsError::Unsupported => String::from("not supported on this volume (-ENOTSUP)"),
            VfsError::Backend(crate::fs::vfs::BUSY) => String::from(crate::fs::vfs::BUSY_WORDS),
            VfsError::Backend(s) => alloc::format!("backend: {}", s),
        }
    }
    // SPLIT 1 OF 2 — the hard read ceiling: the ring-3 window THIS CHIP maps. Not a preference about
    // the file manager, which is why it is a `target_arch` LAWS §3 allows; `shell::read_el0_image`
    // carries the identical pair of lines for the identical reason and is the other launcher.
    #[cfg(target_arch = "aarch64")]
    let cap: u64 = crate::arch::aarch64::xwin::IMAGE_CAP as u64; // RING3ABI2 M5: the 4 MiB ELF window (was the 16 KiB classic window — a LUMEN.ELF double-click was refused as oversize)
    #[cfg(not(target_arch = "aarch64"))]
    let cap: u64 = crate::arch::syscall::user_image_cap() as u64; // RING3ABI2 M6: the image cap (RING3WIN), not the 16 KiB fixed window
    // The reap-then-ceiling pre-check moved to [`run_act`] (rmbp-7 QUARRY) — same two steps, same
    // order, same refusal line, but arch-neutral, because the ceiling is Quarry's table's and not
    // this arch's. By the time this body runs the table is reaped and has a free slot.
    // QUARRYPRINCIPAL C5 (SR10298): the program is read as the person
    let mt = match Actor::person() {
        Ok(a) => a,
        Err(w) => return String::from(w.clause()),
    };
    let st = match mt.stat(path) {
        Ok(s) => s,
        Err(e) => {
            let s = why(e);
            serial_println!("[quarry] launch REFUSED path={} reason=stat ({})", path, s);
            return s;
        }
    };
    if matches!(st.kind, NK::Dir) {
        return String::from("is a directory (-EISDIR)");
    }
    if st.size == 0 {
        serial_println!("[quarry] launch REFUSED path={} reason=empty", path);
        return String::from("empty file");
    }
    if st.size > cap {
        let s = alloc::format!("{} bytes exceeds the {}-byte user window (-E2BIG)", st.size, cap);
        serial_println!("[quarry] launch REFUSED path={} reason=oversize ({})", path, s);
        return s;
    }
    // SPLIT 2 OF 2 — the expected `e_machine`: the instruction set THIS CHIP decodes. Same hardware
    // reason, same two constants, same wording as `shell::read_el0_image`'s pair. `WANT_NAME` keeps
    // the aarch64 refusal text byte-for-byte what it was ("not an aarch64 ELF64 …").
    #[cfg(target_arch = "aarch64")]
    const WANT_MACHINE: u16 = 183; // EM_AARCH64
    #[cfg(not(target_arch = "aarch64"))]
    const WANT_MACHINE: u16 = 62; // EM_X86_64
    #[cfg(target_arch = "aarch64")]
    const WANT_NAME: &str = "aarch64";
    #[cfg(not(target_arch = "aarch64"))]
    const WANT_NAME: &str = "x86-64";
    let elf_bad = |b: &[u8]| -> Option<String> {
        if !(b.len() >= 20 && b[0..4] == [0x7F, b'E', b'L', b'F']) {
            return None;
        }
        let machine = u16::from_le_bytes([b[18], b[19]]);
        (b[4] != 2 || b[5] != 1 || machine != WANT_MACHINE).then(|| alloc::format!("not an {} ELF64 (class {} data {} machine {})", WANT_NAME, b[4], b[5], machine))
    };
    // MEMROOM (SBRKCEIL A3, Quarry's launch read): the head first — an ELF image for another class, byte order or
    // machine is refused for 64 bytes, never its size — then the whole-file read is charged (held across it).
    let head = match mt.read(path, 0, 64) {
        Ok(b) => b,
        Err(e) => {
            let s = why(e);
            serial_println!("[quarry] launch REFUSED path={} reason=read ({})", path, s);
            return s;
        }
    };
    if let Some(s) = elf_bad(&head) {
        serial_println!("[quarry] launch REFUSED path={} reason=elf ({})", path, s);
        return s;
    }
    let _copy = match crate::usermem::image_copy_charge(path, st.size) {
        Ok(h) => h,
        Err(_) => {
            serial_println!("[quarry] launch REFUSED path={} reason=memory bytes={}", path, st.size);
            return alloc::format!("not enough memory to read its {} bytes now (-ENOMEM)", st.size);
        }
    };
    let bytes = match mt.read(path, 0, st.size as usize) {
        Ok(b) => b,
        Err(e) => {
            let s = why(e);
            serial_println!("[quarry] launch REFUSED path={} reason=read ({})", path, s);
            return s;
        }
    };
    if let Some(s) = elf_bad(&bytes) {
        serial_println!("[quarry] launch REFUSED path={} reason=elf ({})", path, s); // the full copy, checked again
        return s;
    }
    // RING3ABI2 M6 (B333): the PROGRAM decides, exactly as a typed bare name does (`shell::exec_detaches`):
    // its `.note.unaos.app` flags through the shared core's rule (`midden_core::launch_mode`). A window or a
    // resident server detaches below (the `bg` seam); a console program is handed to the shell window as the
    // line `run <path>` — the DOCKPIN verb seam (`dock::post_line_launch`), run by `shell::dispatch_command`
    // exactly as typed, so its output lands in a console and its exit status is printed there.
    let flags = midden_core::app_note_flags(&bytes).unwrap_or(0);
    if midden_core::launch_mode(flags) == midden_core::LaunchMode::Foreground && crate::video::dock::LINE_LAUNCH_DRAINED {
        if path.contains(char::is_whitespace) {
            serial_println!("[quarry] launch REFUSED path={} reason=foreground-path-has-space", path);
            return String::from("a console program whose path has a space cannot be handed to `run` (rename it)");
        }
        let line = alloc::format!("run {}", path);
        crate::video::dock::post_line_launch(&line);
        serial_println!(":: QUARRY-LAUNCH: {} — note flags={} -> foreground: the shell window runs `{}` ::", path, flags, line);
        return alloc::format!("running in the shell: {}", line);
    }
    // (A console program on a build whose render body does not drain the line seam — every aarch64 build
    // today, `dock::LINE_LAUNCH_DRAINED` — still detaches, as every double-click did before M6.)
    let n = bytes.len();
    match crate::origin::with(crate::origin::Origin::Glass, || { #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] { match file { Some(f) => crate::arch::syscall::spawn_user_image_bg_argv(&bytes, &[path, f]), None => crate::arch::syscall::spawn_user_image_bg_argv(&bytes, &[path]) } } #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] { crate::arch::syscall::spawn_user_image_bg(&bytes) } }) { // DIALOG2 (B404): a Quarry double-click is the GLASS's launch. QUARRYLAUNCH (rmbp-ledger B754): with the one-instance gate armed it spawns with argv [path] (`bg <path>`'s shape) so the gate sees it; knob-off the old call; LINE-NEUTRAL fold
        Ok((pid, asid, entry)) => {
            // WINTITLE — a double-click launch names its windows exactly as `bg` does; the file
            // manager knows the path, so the window it opens carries the program's name rather than
            // the window seam's generated label. See `wm::app_name_arm`.
            //
            // WINTITLE-LATE — and this arm is RETROACTIVE, which is what makes it correct here at
            // all. `spawn_user_image_bg` has already made the task runnable when it returns
            // (`sched::spawn_user_slot` with `CPU_AUTO` — another core), so the child reaches
            // `SYS_WIN_CREATE` before this line as often as not: render13 boot 1 sent six launches
            // down this exact seam and only two of the six windows came out named
            // (`docs/dev/evidence/orin27/render13-boot1-comp.log`). `app_name_arm` therefore also
            // re-titles the windows this owner has ALREADY opened, so the launcher is not made to
            // win a race it has no way to win from out here. Arming inside the arch spawn would
            // narrow that window, never close it, and it is `arch/*/syscall.rs`.
            crate::video::wm::app_name_arm(crate::video::wm::owner_of_launch(asid), path);
            JOBS.lock().push(Job { pid, asid, name: String::from(path) });
            serial_println!(
                ":: QUARRY-LAUNCH: {} — {} bytes, entry {:#x}, pid={} asid={} note flags={} DETACHED (spawn_user_image_bg, the same seam `bg` takes) ::",
                path, n, entry, pid, asid, flags
            );
            alloc::format!("started pid {}", pid)
        }
        Err(e) => { #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] if e == crate::arch::syscall::ONEINSTANCE_RAISED { serial_println!("[quarry] launch path={} -> running; raised (one instance)", path); return String::from(e); } // QUARRYLAUNCH (B754): the gate raised the running instance — no job, no REFUSED line; LINE-NEUTRAL fold
            serial_println!("[quarry] launch REFUSED path={} reason=spawn ({})", path, e);
            String::from(e)
        }
    }
}

/// The SECOND and LAST arm (rmbp-7 QUARRY2; it was the third until QUARRYLAUNCH deleted the x86
/// shim above it): aarch64 with `desktop_firmware` but **no EL0 layer** — neither
/// `baremetal` nor `tegra_el0`. Quarry's window, tree, list, scrolling and gestures all compile and
/// work here; what is absent is the ring-3 machinery underneath the launch seam, so there is no
/// `arch::syscall::spawn_user_image_bg` to spawn with and no `uslots::USER_REGION_SIZE` to size the
/// refusal against.
///
/// It REFUSES, out loud, naming the missing layer — it does not silently no-op, and it does not fake
/// a pid. That is Quarry's own idiom rather than a new one: every other impossible launch in this file
/// prints `[quarry] launch REFUSED path=… reason=…` and hands the same sentence back to the path bar
/// (`reason=stat`, `reason=empty`, `reason=oversize`, `reason=job-table-full`, `reason=spawn`), so an
/// operator who double-clicks a program on a ringless board reads *why* in the window and the serial
/// log carries the matching line. `REFUSED` and never `DECLINE`: the vocabulary distinction that word
/// once carried was against the x86 shim (which had the rings and lacked a mount table), and that
/// shim is gone — this is the only refusal left, and what it names is a MISSING LAYER the reader can
/// turn on, which is `REFUSED`'s meaning everywhere else in this file.
///
/// No facade is invented. `arch/aarch64/mod.rs` declines to publish `syscall`/`uslots` outside the EL0
/// features deliberately, and a `crate::arch::spawn_user_image_bg` shim that answered `Err` here would
/// be exactly the fiction that preamble refuses; the dispatch is kept at the call site instead, which
/// is also what [`super::super::dock`]'s focus seam does one file over (`ba3e9b62`).
#[cfg(all(
    target_arch = "aarch64",
    not(any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0"))
))]
fn launch(path: &str, _file: Option<&str>) -> String {
    serial_println!(
        "[quarry] launch REFUSED path={} reason=no-el0-layer (this aarch64 build has none of `baremetal` / `tegra_el0` / `virt_el0`, so `arch::syscall`/`uslots` are not compiled)",
        path
    );
    String::from("no EL0 layer in this build (needs `baremetal`, `tegra_el0` or `virt_el0`)")
}

/// Perform an [`Act`] decided inside the model lock, with that lock RELEASED, then record its
/// one-line result back into the model for the path bar.
fn run_act(act: Act) {
    let line = match act {
        Act::None => return,
        // FILETYPE (B307): every opener — launch, viewer, editor, image viewer, a program —
        // goes through the ONE dispatch. Latching (facet, fileview, textedit) is kept there,
        // for the click-router stack-depth reason each of those modules states.
        Act::Open { opener, path, mime } => openers::open(&opener, &path, &mime),
        Act::NoOpener { path, mime, why } => {
            // The honest census, naming the TYPE and how to give it an opener.
            serial_println!(
                "[quarry] open UNHANDLED path={} type={} kind={} handler=none — no opener for {}{} (set one: `assoc {} <opener>`, or per file `setfattr {} una:preferred=<opener>`)",
                path, mime, kind_token(&mime), mime, why, mime, path
            );
            alloc::format!("no opener for {}{}", mime, why)
        }
    };
    if let Some(m) = MODEL.lock().as_mut() {
        m.status = Some(line);
    }
}

// ── Painting ────────────────────────────────────────────────────────────────────────────────────

/// Blit one filled rect into the surface. Clamped to the surface BEFORE the loop runs, so the bound is
/// always reachable and the trip count is bounded by the surface — the `user-stat::fill_rect` rule,
/// which exists because an unclamped bound compiled to a ~2^64-iteration row loop there.
fn fill(px: &mut [u32], g: &Geom, x: usize, y: usize, w: usize, h: usize, c: u32) {
    let xe = (x + w).min(g.w);
    let ye = (y + h).min(g.h);
    let mut r = y.min(g.h);
    while r < ye {
        let base = r * g.w;
        let mut col = x.min(g.w);
        while col < xe {
            px[base + col] = c;
            col += 1;
        }
        r += 1;
    }
}

/// One-pixel keyline rectangle.
fn keyline(px: &mut [u32], g: &Geom, r: Rect, c: u32) {
    fill(px, g, r.x, r.y, r.w, 1, c);
    fill(px, g, r.x, r.y + r.h.saturating_sub(1), r.w, 1, c);
    fill(px, g, r.x, r.y, 1, r.h, c);
    fill(px, g, r.x + r.w.saturating_sub(1), r.y, 1, r.h, c);
}

/// QUARRYHOVER (B647): the kit's hover face over a row — GLASSKIT's `sidebar_row` wash (`theme::hairline`, a
/// rounded pill at `DIMS.row_radius`), drawn through `video::draw` so the file manager's rows light exactly as
/// the Settings column's do. No colour literal: the ink is a theme role, the radius the kit's table.
pub(super) fn hover_wash(px: &mut [u32], g: &Geom, x: usize, y: usize, w: usize, h: usize) {
    use crate::video::draw;
    let mut s = draw::Surf::new(px, g.w);
    let r = draw::Rect::new(x as i32, y as i32, w as i32, h as i32);
    draw::fill_rrect(&mut s, r, crate::ui::px(draw::DIMS.row_radius) as i32, draw::Ink::argb(theme::hairline()));
}

/// QUARRYFONT — draw ASCII text, clipped to `max_x`, through the SHARED anti-aliased face.
///
/// The body was a `font8x8::legacy::BASIC_LEGACY` lookup whose every set bit was filled as a
/// `ts`x`ts` square of flat ink. That is what Peter sees as blocky on the rMBP's 2880x1800 panel,
/// and the cause is the 1-bit table, not the scale: two ink states give a staircase edge at ANY
/// size, and replication multiplies the tread without adding information (fonts.md §2). Every other
/// piece of chrome moved to `font::glyph` at 6ef5c843; this window could not follow because the
/// module had no SURFACE blit — `draw_row` takes one scanline of a strip's scratch, `draw_glyph_fb`
/// writes a `FrameBuffer`. FONTS2X added `font::draw_text`, which is exactly this shape, and this
/// call is the whole of the conversion.
///
/// The clip contract is unchanged, which is why no caller here moved: a glyph that does not fit
/// WHOLE inside the box ends the string, and the return is the pen x after the last glyph drawn.
/// `g.face` is a field read, and `glyph`'s four-arm match therefore stays live for both rasters —
/// priced in this commit's body rather than assumed, because `font.rs`'s tail rule says a face the
/// optimizer cannot see through keeps every atlas in the image.
fn text(px: &mut [u32], g: &Geom, x: usize, y: usize, s: &[u8], max_x: usize, fg: u32) -> usize {
    crate::video::text::draw_text(px, g.w, max_x.min(g.w), g.h, x, y, s, fg, false, g.face)
}

/// The disclosure marker: a right-pointing triangle when collapsed, down-pointing when expanded.
/// Drawn rather than spelled, because neither face's ASCII page has a triangle and a `>`/`v` pair
/// reads as text the operator might try to select. QUARRYFONT keeps `ts` here: this is ORNAMENT, and
/// a replication factor is the right unit for a shape the code draws itself.
fn disclosure(px: &mut [u32], g: &Geom, x: usize, y: usize, open: bool, c: u32) {
    let n = 4 * g.ts;
    for i in 0..n {
        if open {
            // Down-pointing: row `i` runs `x+i ..= x+i+2*(n-i)`, so the widest row is the top one and
            // the apex is at the bottom. Every row's midpoint is `x + n`, so the glyph is centred.
            let w = 2 * (n - i);
            fill(px, g, x + i, y + i, w, 1, c);
        } else {
            // Right-pointing: column `i` runs `y+i ..= y+i+2*(n-i)`, so the widest column is the left
            // one and the apex is at the right. Every column's midpoint is `y + n`, which is what
            // lets the caller centre the marker on the row with a single offset.
            let h = 2 * (n - i);
            fill(px, g, x + i, y + i, 1, h, c);
        }
    }
}

/// Render a `VfsTime` into the list pane's 16-column `YYYY-MM-DD HH:MM` field.
///
/// `None` — a medium with no stamp (native UnaFS answers `None` for every row) or a FAT entry whose
/// on-disk field was all-zero — renders as a dash, never a fabricated 1980 date. That is vfs.md
/// §12.3's ruling, and this is the second RENDERER of the one stamp type, not a second decoder:
/// `shell::vfs_mtime_field` owns the 19-char `ls -l` field and this owns the 16-char column, both over
/// [`VfsTime`], which is where the decoding actually happens.
fn mtime_field(ts: Option<&VfsTime>) -> String {
    match ts {
        None => String::from("       -        "),
        Some(t) => {
            // TZLOCALE (B701): the stamp is UTC civil; the one locale prints it (UTC + ymd-24 = the old `YYYY-MM-DD HH:MM`).
            let u = crate::clock::unix_from_civil(t.year as i64, t.month as u32, t.day as u32, t.hour as u32, t.min as u32, t.sec as u32);
            crate::clock::locale::fmt_stamp(crate::clock::locale::Painter::Quarry, u)
        }
    }
}

/// Render a byte count right-aligned in `w` characters, with a `K`/`M`/`G` suffix once it stops
/// fitting. Exact below 100 000 bytes — a file manager that rounds a small file is annoying.
fn size_field(bytes: u64, w: usize) -> String {
    let s = if bytes < 100_000 {
        alloc::format!("{}", bytes)
    } else if bytes < 100 * 1024 * 1024 {
        alloc::format!("{}K", bytes / 1024)
    } else if bytes < 100 * 1024 * 1024 * 1024 {
        alloc::format!("{}M", bytes / (1024 * 1024))
    } else {
        alloc::format!("{}G", bytes / (1024 * 1024 * 1024))
    };
    let pad = w.saturating_sub(s.len());
    let mut out = String::new();
    for _ in 0..pad {
        out.push(' ');
    }
    out.push_str(&s);
    out
}

fn repaint_locked(m: &Model, px: &mut [u32]) {
    let g = &m.geom;
    // QUARRYFONT — the two units, named apart. `cell_w` is the glyph ADVANCE and drives every column
    // count and clip below; `mark_w` is the disclosure triangle's width and drives the indent ladder.
    // They were one number (`cell()`) only because a doubled 8x8 bitmap is square.
    let _cell_w = g.cell_w(); // QUARRY2 (B336): the list columns read it inside `columns::layout` now

    // ── the path bar ────────────────────────────────────────────────────────────────────────────
    fill(px, g, 0, 0, g.w, g.bar_h(), theme::surface_window());
    fill(px, g, 0, g.bar_h() - 1, g.w, 1, theme::line_subtle());
    let mut label: Vec<u8> = Vec::new();
    label.extend_from_slice(m.cwd.as_bytes());
    if m.list_truncated {
        label.extend_from_slice(b"  (list truncated)");
    }
    // The activation result rides the path bar. It is the ONLY feedback a launch has — this window
    // has no console — so it is drawn even when it is a refusal, and especially then.
    if let Some(s) = &m.status {
        label.extend_from_slice(b"  -  ");
        label.extend_from_slice(s.as_bytes());
    }
    text(px, g, PAD(), g.ts, &label, g.w - PAD(), theme::text_primary());

    // ── the tree pane ───────────────────────────────────────────────────────────────────────────
    let tp = g.tree_pane();
    fill(px, g, tp.x, tp.y, tp.w, tp.h, theme::surface_content());
    keyline(px, g, tp, theme::line_subtle());
    tree_rows_paint(m, px, 0, m.tree_visible()); // SCROLLPANES (B777): the one tree row painter (full paint and strip); the bar is wm's

    // ── the divider ─────────────────────────────────────────────────────────────────────────────
    fill(px, g, tp.x + tp.w, tp.y, 1, tp.h, theme::line_subtle());

    // ── the list pane ───────────────────────────────────────────────────────────────────────────
    let lp = g.list_pane();
    let li = lp.inner();
    fill(px, g, lp.x, lp.y, lp.w, lp.h, theme::surface_content());
    keyline(px, g, lp, theme::line_subtle());
    let lvis = m.list_visible();
    let lsb = if m.list.len() > lvis { SBW() } else { 0 };
    let body_y = columns::paint_list(m, px, li, lsb, lvis); // QUARRY2 (B336): the header (sortable, with a chevron) and the NAME SIZE MODIFIED TYPE ORIGIN columns
    let _ = body_y; // SCROLLVIEW (B764): the list's bar is wm's one widget (`wm::scrollbar_paint`, from `repaint`)
    q3_paint(m, px, li); ops::paint_overlay(m, px); // QUARRY3 (B413): icon view, sidebar, toolbar + path bar; then QUARRYOPS — the context menu and the inline edit field, over the finished frame
}

/// Repaint the whole surface and present it.
///
/// One `wm::present` per call. The scroll path costs exactly this — see `quarry.md` §5: there is no
/// per-row damage rectangle here because `SYS_WIN_PRESENT_ROWS`' kernel twin, `wm::present_rows`, is
/// reached only from the x86 syscall arm today, and a row-band present that only one arch honours is
/// not a mechanism, it is a fork.
fn repaint() {
    let guard = MODEL.lock();
    let Some(m) = guard.as_ref() else {
        return;
    };
    let mut surf = SURF.lock();
    if surf.is_empty() {
        return;
    }
    let _paint = columns::PaintMark::new(); // QUARRYIO (B660): this task is painting until the surface is drawn (a read in here is `io_in_paint`)
    {
        // SMALLFIX4 (SECREVIEW F6): `surf` IS `w * h` ARGB8888 words (allocated by `open`, never resized), so
        // the view is a plain reborrow — the old `Vec<u8>`-as-`[u32]` cast leaned on an alignment Rust does not promise.
        let px: &mut [u32] = &mut surf[..];
        repaint_locked(m, px);
        panes_register(WIN.load(Ordering::Relaxed), m, px); // SCROLLVIEW (B764) · SCROLLPANES (B777): every pane's model and its bar
    }
    drop(surf);
    let id = WIN.load(Ordering::Relaxed);
    drop(guard);
    if id != wm::WIN_NONE {
        let _ = wm::present(id);
        PAINTS.fetch_add(1, Ordering::Relaxed);
    }
}

// ── Lifecycle ───────────────────────────────────────────────────────────────────────────────────

/// Is Quarry's window live? (A PARKED window is still live — see [`on_glass`].)
pub fn is_open() -> bool {
    WIN.load(Ordering::Relaxed) != wm::WIN_NONE
}

/// QUITLEAK — **Quarry's window id, or [`wm::WIN_NONE`].** The one read another module needs, and
/// the same accessor `pulsewin::win` is: `winmenu`'s app-menu `Quit` arm asks it whether the window
/// it is about to reap is THIS module's, and routes to [`close`] when it is. `is_open` cannot answer
/// that question — it says a window exists, not which one — so the arm needs this and not that.
pub fn win() -> wm::WinId {
    WIN.load(Ordering::Relaxed)
}

/// QUITLEAK — `(closes, last_seal)`: the count of closes that ran [`close`]'s teardown, and the
/// [`LAST_SEAL`] bits that close latched about itself. Read by `winmenu::appquit_selftest`.
pub fn close_census() -> (u32, u32) {
    (CLOSES.load(Ordering::Acquire), LAST_SEAL.load(Ordering::Acquire))
}

/// Is Quarry's window live **and on the glass**?
///
/// `wm` expresses "minimised" as a POSITION: the row's `z` drops below `SHELL_Z`, it stops
/// compositing, and the dock is the way back. So [`is_open`] alone is the wrong question for the
/// KEYBOARD — a parked Quarry that kept first refusal on arrows and `<Enter>` would be eating keys for a
/// window the operator cannot see, which is the same defect in kind as typing into a hidden shell.
/// The pointer needs no equivalent guard: `wm::hit_test` does not report a row that is not
/// compositing, so [`press_route`] already declines a parked window by construction.
///
/// SO9: this is no longer the WHOLE keyboard gate, it is one conjunct of it. [`key_route`] binds a
/// key only when Quarry also HOLDS FOCUS; being on the glass is necessary and was never sufficient.
/// It is still asked, and still load-bearing, because [`close`] does not release focus — `FOCUS_ASID`
/// can name [`OWNER`] with no row left to route to. The WHEEL keeps this as its only guard, for the
/// reason [`key_route`]'s header gives.
fn on_glass() -> bool {
    let id = WIN.load(Ordering::Relaxed);
    id != wm::WIN_NONE && wm::info(id).map(|i| i.z > wm::shell_z()).unwrap_or(false)
}

/// POSFIX — how many times [`open`] re-asks `video::panel_info_nonblocking()` before it declines.
/// The same bound LOCKFIX gave `inwedge_selftest`'s released read, for the same reason: enough that
/// only a genuinely stuck holder can exhaust it, small enough that exhausting it is bounded work.
const PANEL_TRIES: u32 = 64;

/// Open Quarry. Idempotent — a second call raises the existing window rather than minting a second.
///
/// Every failure arm prints exactly one `[quarry] DECLINE reason=…` line and leaves no half-built
/// state: the surface is allocated and fully painted BEFORE the row names it, so the compositor can
/// never read an unpainted buffer, and a failed `wm::create_at` drops the allocation on the way out.
pub fn open() {
    if is_open() {
        let id = WIN.load(Ordering::Relaxed);
        wm::focus_changed(OWNER);
        serial_println!("[quarry] open SKIP reason=already-open win={}", id);
        return;
    }
    // POSFIX — the panel read on the dock-click path, through LOCKFIX's one door.
    //
    // WHY THIS ONE WAS STILL BLOCKING. `open()` looks like boot furniture — `desktop_firmware` calls it once
    // while the desktop is being built — but it has a SECOND caller and that one is an input event:
    // the dock's pinned tile latches `request_open()`, and `service()` drains the latch from
    // `syscall.rs`'s strip-press arm, i.e. from the preemptible `usb-pump`/`input` band, the exact
    // band INWEDGE convicted. A blocking `WRITER.lock()` there is boot 8 with a file manager on the
    // other end of it, and being a heavyweight one-shot makes it worse, not better: this function
    // goes on to allocate, read a volume and mint a window, so a tick landing inside the acquire is
    // likelier here than anywhere else on the band.
    //
    // WHY BOUNDED-RETRY RATHER THAN A BARE DECLINE. `wheel_route`'s single-shot decline is right for
    // a detent — an event with no second chance and a cheap loss. An open is a deliberate operator
    // gesture, and losing it to an instantaneous lock race would read as a dead dock tile. Panel
    // geometry is also, unlike a detent, STATIC: the answer a retry gets is the answer the first try
    // wanted. So we retry the non-blocking door — never blocking, never masked ACROSS a retry (each
    // try masks and releases inside `panel_info_nonblocking`), so the holder can always run — with
    // the same bound and the same `tries=` accounting LOCKFIX gave `inwedge_selftest`'s released
    // read.
    //
    // AND IF EVERY TRY REFUSES: re-latch and say so. The request goes BACK into `REOPEN`, so the next
    // `service()` pass reopens with no further operator action, and the DECLINE line names the
    // reason. What is not on the table is guessing: an `open()` that proceeded on stale or zero
    // geometry would size the window, the dock-strip check and the surface allocation off a lie.
    let mut tries = 0u32;
    let (pw, ph) = loop {
        if let Some(i) = crate::video::panel_info_nonblocking() {
            break (i.width, i.height);
        }
        tries += 1;
        if tries >= PANEL_TRIES {
            REOPEN.store(true, Ordering::Release);
            serial_println!(
                "[quarry] DECLINE reason=panel-busy tries={} (re-latched — the next dock press reopens; POSFIX declines rather than block on the panel from the input band)",
                tries
            );
            return;
        }
        core::hint::spin_loop();
    };
    if tries != 0 {
        serial_println!("[quarry] open panel-contended tries={} panel={}x{}", tries, pw, ph);
    }
    let Some(g) = geometry(pw, ph) else {
        serial_println!(
            "[quarry] DECLINE reason=panel-below-floor panel={}x{} floor={}x{}",
            pw, ph, FLOOR_W(), FLOOR_H()
        );
        return;
    };
    // CONSOLEWIN, applied to a second tenant — `desktop_uefi`'s law, unchanged in substance and unchanged in
    // reason. Quarry is an ordinary `wm` row, so the kernel draws it the ordinary control cluster,
    // including a MINIMISE disc. Minimise is a position: the row drops below `SHELL_Z`, stops
    // compositing, and the only gesture that brings it back is the dock — including its own pinned
    // tile, which is a tile IN that strip and therefore no escape from this. `dock::Layout::for_panel`
    // answers `None` when the strip will not fit at `MAX_WINDOWS` rows, and a control that hides a
    // window with no way back is worse than no window. `MAX_WINDOWS` and not the live count, because
    // the check must hold for every table state this boot can reach.
    //
    // This is also, stated plainly rather than discovered later, what keeps the QEMU raspi4b gate
    // honest: 640x480 cannot host a twelve-tile dock, so Quarry DECLINES there and the video witness
    // battery — which asserts exact panel pixels and knows nothing of a file manager — is unperturbed.
    // The bench panel (1920x1200) hosts the strip, so that is where the window actually opens, and the
    // armed bench-geometry run is where its effect on that battery is measured rather than assumed.
    if crate::video::dock::Layout::for_panel(crate::video::wincap::dock_rows(pw, ph), pw, ph).is_none() {
        serial_println!(
            "[quarry] DECLINE reason=dock-cannot-host-full-strip panel={}x{} rows={} (the minimise disc would have no way back, and neither would the pinned tile)",
            pw, ph, crate::video::wincap::dock_rows(pw, ph)
        );
        return;
    }
    let len = g.w * g.h * 4;
    {
        let mut surf = SURF.lock();
        surf.clear();
        if surf.try_reserve_exact(g.w * g.h).is_err() {
            serial_println!("[quarry] DECLINE reason=alloc len={}", len);
            return;
        }
        surf.resize(g.w * g.h, 0); // SMALLFIX4 (F6): words; `len` stays the byte length `wm` is handed
    }
    // The model, then the first full paint, then the row. `repaint` needs no window (it presents only
    // when one exists), so this ordering costs nothing and buys the "never composite a blank surface"
    // property `Window::presented` exists to enforce for ring-3 apps.
    *MODEL.lock() = Some(Model::new(g));
    if let Some(m) = MODEL.lock().as_mut() {
        m.settle();
    }
    repaint();

    let Some((_scale, ow, oh)) = wm::spawn_geometry_native(g.w, g.h) else {
        serial_println!("[quarry] DECLINE reason=geometry-unavailable");
        *MODEL.lock() = None;
        *SURF.lock() = Vec::new(); // SURFACELEAK (B1033): no window was made, so no capacity is kept
        return;
    };
    // Centred in the WORK AREA — below the menu bar's reservation and above the bottom instrument
    // strip — so an enabled bar never covers the path bar. At `top_chrome_h == 0` this is a plain
    // panel centring, unchanged.
    let wtop = crate::ui_status::top_chrome_h(pw, ph);
    let ox = pw.saturating_sub(ow) / 2;
    let oy = wtop
        + ph.saturating_sub(wtop)
            .saturating_sub(crate::ui_status::chrome_h(ph))
            .saturating_sub(oh)
            / 2;
    let base = SURF.lock().as_ptr() as usize;
    let id = wm::create_at_native(
        OWNER,
        base,
        len,
        g.w as u32,
        g.h as u32,
        (g.w * 4) as u32,
        b"Quarry",
        ox + wm::BORDER(),
        oy + wm::TITLE_H() + wm::BORDER(),
    );
    if id == wm::WIN_NONE {
        serial_println!("[quarry] DECLINE reason=create-failed");
        *MODEL.lock() = None;
        *SURF.lock() = Vec::new(); // SURFACELEAK (B1033): no window was made, so no capacity is kept
        return;
    }
    WIN.store(id, Ordering::Relaxed); wm::winid_register_close_hook(&WIN, "quarry", close_hook); LAST_PTR.store(u64::MAX, Ordering::Relaxed); // QUARRYHOVER (B647): the hover pass reads the pointer afresh over the new window. WINID (SO1(b)) — ⚠ SAME-LINE fold, line-NEUTRAL. Same argument as pulsewin's: `close()` clears this cell and `press_route` is its only caller, so a close taken by the router's furniture arm would free the row and leave this cell naming a re-issuable slot. render7 is the boot where this window WAS re-issued the console's id (`[quarry] open win=1` after `close-furniture win=1`).
    wm::focus_changed(OWNER);
    let (roots_n, tn, ln) = {
        let gd = MODEL.lock();
        gd.as_ref()
            .map(|m| (m.tree.iter().filter(|r| r.depth == 0).count(), m.tree.len(), m.list.len()))
            .unwrap_or((0, 0, 0))
    };
    serial_println!(
        "[quarry] open win={} surf={}x{} ts={} box={}x{} at ({},{}) volumes={} tree-rows={} list-rows={} cwd={} face={} cell={}x{}",
        id, g.w, g.h, g.ts, ow, oh, ox, oy, roots_n, tn, ln,
        MODEL.lock().as_ref().map(|m| m.cwd.clone()).unwrap_or_default(),
        g.face.name(), g.cell_w(), g.cell_h()
    );
    census("open");
    repaint();
}

/// The three lines that make v2's four claims READABLE in a headless capture, printed at open and on
/// every refresh. None of them is a verdict; they are measurements, and each one answers a bench
/// complaint in the terms it was made in.
///
///  * `volumes=` — the mount prefixes and the ROOT rows they reduced to. `/boot listed twice` is
///    convicted or cleared by comparing the two lists, without a photograph.
///  * `reads=/hits=/cycles=` — the cost of the listing path. `reads` is seam calls actually made,
///    `hits` is the calls the cache answered; on this machine an open used to make four and now
///    makes two, and the number says so.
///  * `census=` — the DIRECTORY ITSELF, by name and size, up to [`CENSUS_MAX`] entries. "Where is
///    vug, where is the kernel" is a question about content, so the content is on the wire.
fn census(when: &str) {
    let g = MODEL.lock();
    let Some(m) = g.as_ref() else {
        return;
    };
    let roots: Vec<&str> = m.tree.iter().filter(|r| r.depth == 0).map(|r| r.path.as_str()).collect();
    serial_println!(
        "[quarry] {} volumes mounts={:?} roots={:?} tree-rows={} (a mount claimed by another mount is not a root — that is the duplicate-/boot rule)",
        when, m.mounts, roots, m.tree.len()
    );
    serial_println!(
        "[quarry] {} cost reads={} hits={} cycles={} cache={}/{} gen={}",
        when, m.reads, m.hits, m.read_cycles, m.cache.len(), MAX_CACHE, m.cache_gen
    );
    let dirs = m.list.iter().filter(|e| matches!(e.kind, NodeKind::Dir)).count();
    let mut names = String::new();
    for e in m.list.iter().take(CENSUS_MAX) {
        if matches!(e.kind, NodeKind::Dir) {
            names.push_str(&alloc::format!(" {}/", e.name));
        } else {
            names.push_str(&alloc::format!(
                " {}{}({})",
                e.name,
                if is_executable(&e.name) { "*" } else { "" },
                e.size
            ));
        }
    }
    serial_println!(
        "[quarry] {} census cwd={} entries={} dirs={} files={} truncated={} names:{}{}",
        when, m.cwd, m.list.len(), dirs, m.list.len() - dirs, m.list_truncated, names,
        if m.list.len() > CENSUS_MAX { " ..." } else { "" }
    );
    if let Some(e) = &m.err {
        serial_println!("[quarry] {} census ERROR cwd={} {}", when, m.cwd, e);
    }
}

/// Close Quarry and release its surface. Safe to call when not open — and that contract is now
/// load-bearing rather than incidental: since QUITLEAK the app menu's `Quit` arm calls this for the
/// window it owns, and `winmenu` has no lock of ours and no way to serialise against a close the
/// dock or the close disc took a moment earlier. The `WIN` swap below is the whole guard: exactly
/// one caller can observe a live id, and every other one returns having done nothing.
pub fn close() {
    let id = WIN.swap(wm::WIN_NONE, Ordering::Relaxed);
    if id == wm::WIN_NONE {
        return;
    }
    // `wm::close` first: the row must stop naming the buffer before the buffer goes away. It spins on
    // the drain barrier, so it is called with no lock of ours held.
    wm::scroll_clear(id); wm::close(id); // SCROLLVIEW (B764): the list's model goes with the window
    closed_free(); // WMCLOSEHOOK (rmbp-ledger B1038): MODEL and SURF go in ONE fn (file tail) that this close and wm's close hook both run
    // SURFACELEAK (B1033): the capacity goes back with the window, after `wm::close` returned (the row cleared under TABLE, then the drain) — facet's close shape; now inside `closed_free`
    // QUITLEAK — latch the SHAPE of this close where a fixture can read it, and count the close. Both
    // cells are RE-READ here, after the teardown, rather than set to a constant because the source
    // above says so: `model_freed`/`surf_released` are the two pieces of heap state `wm::close`
    // provably cannot touch (A29's holder registry clears an id cell), so they are the bits that
    // convict a bypassed `Quit`, and `CLOSES` is the counter that says this path ran at all.
    let seal = (MODEL.lock().is_none() as u32) | ((SURF.lock().is_empty() as u32) << 1); let surf_freed = (SURF.lock().capacity() == 0) as u32; // SURFACELEAK (B1033): `surf_freed` = the capacity itself returned; the seal bits are unchanged (appquit asserts 3)
    LAST_SEAL.store(seal, Ordering::Release);
    CLOSES.fetch_add(1, Ordering::Release);
    serial_println!(
        "[quarry] closed win={} paints={} model_freed={} surf_released={} closes={} surf_freed={}",
        id,
        PAINTS.load(Ordering::Relaxed),
        seal & 1,
        (seal >> 1) & 1,
        CLOSES.load(Ordering::Relaxed), surf_freed
    );
}

// ── Input ───────────────────────────────────────────────────────────────────────────────────────

/// Keyboard. Returns `true` when the key was CONSUMED.
///
/// Arrow keys arrive as una_abi's `KEY_RIGHT` / `KEY_LEFT` / `KEY_DOWN` / `KEY_UP` — the C0 bytes the HID map
/// assigns, decoded once in the driver and published to ring 3 unchanged.
///
/// ### SO9 — THE GATE IS FOCUS, NOT PRESENCE
///
/// This used to say: *"the contract is `video::instgui`'s — while Quarry's window is OPEN it takes
/// first refusal on the keys it binds, and it never swallows a key it does not bind, so the console
/// keeps working underneath for everything else."* The second clause is true and practically empty.
/// `<Enter>` and `<Backspace>` are the two keys a line editor cannot work without, and they are both
/// bound here — so an open-but-unfocused Quarry did not leave "the console working underneath", it
/// left a console that could not run a command or erase a character. Measured on the Orin, render8
/// 2026-09-06: Quarry was on the glass from boot (`desktop_firmware::activate` step 6) and stayed
/// there for the whole session, so `<Enter>` at the shell opened a FILE for every keystroke of the
/// flight, while `[wc-fv] focus raise asid=0xffffff01` says focus was on the CONSOLE for long
/// stretches of it (`docs/dev/LEDGER.md` SO9).
///
/// The remedy is the desktop model Peter asked for — **keys go to the FOCUSED window only.** Quarry
/// binds a key when `wm::focus_asid()` names [`OWNER`], and at no other time; unfocused, every key
/// falls straight through to the drain that called us. Focus arrives the way it does on a Mac: the
/// operator CLICKS the window ([`press_route`] raises through `wm::focus_changed(OWNER)`), or Quarry
/// mints/raises its own window ([`open`]). Focus LEAVES the same way — a click on the console's
/// content is `arch/aarch64/syscall.rs`'s SHELLWIN-PI arm (`focus_changed(owner)`), a click on the
/// bare desktop is `focus_changed(0)`.
///
/// [`on_glass`] stays in the conjunction and is not redundant: [`close`] does not release focus, so
/// `FOCUS_ASID` can still name [`OWNER`] after the window is gone.
///
/// ### R24 — `<Esc>` NO LONGER CLOSES QUARRY
///
/// The `if c == 0x1B { close(); return true; }` arm that stood here is RETRACTED BY RULING, not
/// fixed: *"esc should not close any app windows"* (Peter, 2026-09-06, `docs/dev/RULINGS.md` R24).
/// Esc dismisses MENUS ONLY, and it already does — `strip::key_escape` is asked AHEAD of this
/// function in all three routers (`main.rs:2948`, `main.rs:4578`, `arch/x86_64/syscall.rs:6740`), so
/// the modal surface still gets it first and a bare Esc with nothing down now falls past Quarry
/// untouched. The close disc and the dock tile are the ways out of this window.
///
/// ### The WHEEL is deliberately NOT focus-gated
///
/// [`wheel_route`] resolves the pointer against `wm::hit_test` and scrolls the window UNDER THE
/// CURSOR, which is the same desktop model this gate is enforcing for the keyboard — scroll-under-
/// pointer is not focus theft, and the hit test already stops Quarry taking a detent that belongs to
/// a window above it. Gating it on focus would delete a working gesture no defect asks about. It
/// keeps the [`on_glass`] guard only, exactly as before.
pub fn key_route(ev: crate::pal::Event) -> bool {
    ops::note_key_event(ev, is_open() && wm::focus_asid() == OWNER); // REMFAT C2/C2a (SR10272): every key down and up that reaches this router, before ANY door below takes it — a held key's repeat, and the first key after Quarry got the keyboard back, never confirm a delete // FILEVIEW — the text viewer's arrows / wheel / paging, asked first; it consumes only while ITS
    // window holds focus, so a closed viewer changes nothing below.
    if crate::video::dnd::key(ev) || crate::video::wm::scroll_wheel_ev(ev) || crate::video::fileview::key_route(ev) || crate::video::textedit::key_route(ev) || crate::video::settings::key_route(ev) || crate::video::activity::key_route(ev) || crate::flightring::console_route(ev) || { #[cfg(feature = "uvc")] { crate::drivers::xhci::uvc::key_route(ev) } #[cfg(not(feature = "uvc"))] { false } } {
        return true;
    }
    #[cfg(feature = "facet")]
    if crate::video::facet::key_route(ev) {
        return true;
    }
    // QSCROLL — the WHEEL arrives here, at the seam that already exists, because this function is
    // handed the whole `pal::Event` rather than a keycode and `arch/aarch64/syscall.rs` is a
    // byte-identity-critical file no arc may add a line to (PARITY.md §5.3). The name is a keyboard
    // noun and the event is not one; that trade is stated in [`wheel_route`] and in `quarry.md` §14
    // rather than paid for with an edit to the router. Asked BEFORE the `Event::Key` test for the
    // ordinary reason: the arm below would otherwise decline it and the wheel would fall through to
    // the focus ring, which has no consumer for it either. SO9 keeps it on [`on_glass`] alone — see
    // this function's header, §"The WHEEL is deliberately NOT focus-gated".
    if let crate::pal::Event::Wheel(d) = ev {
        return on_glass() && wheel_route(d);
    }
    // QUARRYOPS — Cmd/Ctrl-C / V arrive as `Action`s; Quarry takes them only while it holds the keyboard.
    if let crate::pal::Event::Action(a) = ev {
        return is_open() && wm::focus_asid() == OWNER && on_glass() && ops::action(a);
    }
    if let crate::pal::Event::KeyUp(_) = ev { return false; } if let crate::pal::Event::Char(ch) = ev { return is_open() && wm::focus_asid() == OWNER && on_glass() && ops::key_char(ch); } let crate::pal::Event::Key(c) = ev else { // KEYCHARS (B718): a layout character goes to the open edit field (rename, new folder, attribute cell) under the same focus+glass gate as a key; LINE-NEUTRAL, code first · REMFAT F3 (SR10272): a key RELEASE (noted at the top of this function, `ops::note_key_event`) still falls through as before
        return false;
    };
    // SO9 — the two facts, read once each, in the order that makes the witness readable.
    let live = is_open();
    let focused = wm::focus_asid() == OWNER;
    if !(focused && on_glass()) {
        if live {
            key_witness(c, focused, false);
        }
        return false;
    }
    // QUARRYOPS — the edit field / Delete / rename / new-folder keys, asked before the table below.
    if ops::key_pre(c) {
        key_witness(c, true, true);
        return true;
    }
    if q3_key(c) { key_witness(c, true, true); repaint(); return true; } if columns::key(c) { key_witness(c, true, true); repaint(); return true; } // QUARRY3 (B413): search field, Quick Look, icon arrows, `<` `>` `v` `/` first; QUARRY2 (B336): `s` sort column, `[`/`]` column width
    let mut acted = true;
    let mut refreshed = false;
    // Decided under the lock, run without it — see [`Act`].
    let mut act = Act::None;
    {
        let mut guard = MODEL.lock();
        let Some(m) = guard.as_mut() else {
            // Focused, on the glass, and no model — the close that is mid-flight. Declined, and said
            // so on the wire: an unwitnessed decline here would read as the SO9 gate firing.
            key_witness(c, true, false);
            return false;
        };
        let _door = livedir::Door::raise(); match c { // NAVREAD (B834): Enter / Backspace navigations through the Door (lowered at the block's end, still under MODEL)
            // Up / Down — move the selection in the focused pane; `settle` does the following.
            una_abi::KEY_UP => match m.focus {
                Pane::Tree => m.tree_sel = m.tree_sel.saturating_sub(1),
                Pane::List => m.list_sel = m.list_sel.saturating_sub(1),
            },
            una_abi::KEY_DOWN => match m.focus {
                Pane::Tree => {
                    if m.tree_sel + 1 < m.tree.len() {
                        m.tree_sel += 1;
                    }
                }
                Pane::List => {
                    if m.list_sel + 1 < m.list.len() {
                        m.list_sel += 1;
                    }
                }
            },
            // Left — in the list, hand focus back to the tree; in the tree, collapse, or step to the
            // parent row when this one is already closed. The Finder gesture, on a keyboard.
            una_abi::KEY_LEFT => match m.focus {
                Pane::List => m.focus = Pane::Tree,
                Pane::Tree => {
                    if m.tree.get(m.tree_sel).map(|r| r.expanded).unwrap_or(false) {
                        m.collapse(m.tree_sel);
                    } else if let Some(d) = m.tree.get(m.tree_sel).map(|r| r.depth) {
                        if d > 0 {
                            let mut i = m.tree_sel;
                            while i > 0 && m.tree[i].depth >= d {
                                i -= 1;
                            }
                            m.tree_sel = i;
                        }
                    }
                }
            },
            // Right — in the tree, expand; a second press on an open row crosses into the list.
            una_abi::KEY_RIGHT => match m.focus {
                Pane::Tree => {
                    if m.tree.get(m.tree_sel).map(|r| r.expanded).unwrap_or(false) {
                        m.focus = Pane::List;
                    } else {
                        m.expand(m.tree_sel);
                    }
                }
                Pane::List => {}
            },
            // Enter — open. In the tree that means "show this directory"; in the list it means
            // "descend into the selected directory", which also expands and reveals it on the left.
            b'\r' | b'\n' => match m.focus {
                Pane::Tree => {
                    let i = m.tree_sel;
                    if i < m.tree.len() {
                        if !m.tree[i].expanded {
                            m.expand(i);
                        }
                        let p = m.tree[i].path.clone();
                        m.navigate(&p);
                    }
                }
                // The KEYBOARD twin of the double-click, and deliberately the SAME function: Enter
                // on a directory descends (as it always did) and Enter on a program runs it. A
                // gesture that exists only on the pointer is a gesture an operator at a serial
                // console cannot reach, and this window is driven from both.
                Pane::List => {
                    let i = m.list_sel;
                    // Read BEFORE the activation: a directory row makes `activate_row` navigate,
                    // which replaces `list` wholesale and resets `list_sel` — so the row this
                    // witness names has to be sampled while it still exists.
                    let was = match m.list.get(i) {
                        Some(e) if matches!(e.kind, NodeKind::Dir) => "dir",
                        Some(_) => "file",
                        None => "none",
                    };
                    act = m.activate_row(i);
                    // QUARRYOPEN — THE KEYBOARD OWED THE SAME LINE THE POINTER OWES. `key_route`'s
                    // own witness says only `key=0x0d focus=1 took=1` — that a byte was consumed,
                    // never what it decided — so an Enter that opened a program and an Enter that
                    // hit a document with no handler were the same line on the wire. Same tail
                    // function as [`press_witness`], so the two gestures cannot drift: the `Some`
                    // arm is an activation, and the `None` arm is a directory (Enter descended, and
                    // the `cd` is already visible on the next `[quarry] open census`).
                    serial_println!(
                        "[quarry] enter row={} kind={} -> {}",
                        i,
                        was,
                        act_tail(&act).unwrap_or_else(|| String::from("cd"))
                    );
                }
            },
            // Backspace — up one level, from wherever the focus is.
            0x08 | 0x7F => {
                let p = parent(&m.cwd);
                m.navigate(&p);
            }
            // `r` — re-read. The mount table is rebuilt AND the directory cache dropped, so a stick
            // plugged after open appears and a card written to from the shell re-reads. This is the
            // operator's half of the cache's invalidation set (module doc §Cost); the other two
            // halves — window open and a volume-generation change — need no gesture.
            b'r' | b'R' => {
                m.invalidate();
                m.reload_roots();
                let cwd = m.cwd.clone();
                m.status = None;
                m.show(&cwd);
                refreshed = true;
            }
            _ => acted = false,
        }
        if acted {
            m.settle();
        }
    }
    run_act(act);
    reap_jobs();
    if refreshed {
        census("refresh");
    }
    if acted {
        repaint();
    }
    key_witness(c, true, acted);
    acted
}

/// SO9 — the routed-key witness's line budget. A per-EVENT family on the input band, so it is capped
/// the way every other one in the tree is (`CLOSE_LOG_MAX` in both `syscall.rs` files is the idiom):
/// enough lines to score a whole bench sitting's worth of gestures, few enough that a stuck key
/// cannot bury the capture the rest of the flight is read from.
const KEY_LOG_MAX: usize = 96;
static KEY_LOG_COUNT: AtomicUsize = AtomicUsize::new(0);

/// SO9 — **one line per key this function was asked about while Quarry's window was live.**
///
/// `focus=1 took=0` is a bound key declined for a reason that is not focus (a close mid-flight);
/// `focus=0 took=0` is the SO9 gate doing its job — the key is on its way to the shell drain;
/// `focus=1 took=1` is Quarry consuming its own key. A capture that shows `focus=0 took=1` on any
/// line is this fix regressed, which is the point of printing `took` beside `focus` rather than
/// inferring one from the other.
///
/// Silent when the window is not live: a board with no file manager on the glass owes no line per
/// keystroke, and the SO9 question is not being asked there.
fn key_witness(c: u8, focus: bool, took: bool) {
    if !crate::pwwire::withhold() && KEY_LOG_COUNT.fetch_add(1, Ordering::Relaxed) < KEY_LOG_MAX { // CONSOLEFIX M3 (B365): nothing while a secret is typed
        serial_println!(
            "[quarry] key_route key={} focus={} took={}",
            crate::pwwire::key_class(c), // CONSOLEFIX M3: a class, never the key (GLASSLAG: flight 22 printed 40+ raw codes)
            focus as u8,
            took as u8
        );
    }
}

/// Pointer press, in PANEL coordinates. Returns `true` when Quarry consumed it.
///
/// Ordering discipline: this asks [`wm::hit_test`] itself and acts only when the TOP-MOST window at
/// the point is Quarry's, so folding the call in ahead of the router's window arms cannot let Quarry
/// steal a press that landed on a window above it. Chrome (title strip, border) and the minimise/zoom
/// discs are deliberately NOT claimed — they fall through to the router's own arms, which is what
/// makes Quarry draggable and parkable like any other row. The CLOSE disc IS claimed, because
/// `wc_close_click` kills an ASID and there is no process behind a kernel owner to kill.
pub fn press_route(x: i32, y: i32) -> bool {
    // FACET — the viewer's window is asked FIRST, and this chain is the whole of its pointer routing.
    //
    // WHY HERE AND NOT IN THE ROUTER. The two files that name every other tenant's press arm —
    // `arch/aarch64/syscall.rs`'s click arm and `arch/x86_64/syscall.rs`'s — are files this arc may
    // not add a line to: the first is compiled into the knob-off `kernel8.img` whose byte-identity
    // proof a single added line breaks (PARITY.md §5.3, and the folded one-liners there are already
    // at their limit), and the second is another lane's. Quarry is named in both, and Facet's only
    // door is Quarry, so chaining costs no line in either and states the dependency truthfully.
    // `facet::press_route` re-asks `wm::hit_test`, so it claims ONLY its own row and an occluding
    // window keeps every press — the same contract the router's own `pulsewin || quarry` pair keeps.
    #[cfg(feature = "facet")]
    if crate::video::facet::press_route(x, y) {
        return true;
    }
    // FILEVIEW — the text viewer's close box / raise, chained here for FACET's reason.
    if crate::video::fileview::press_route(x, y) || crate::video::settings::press_route(x, y) {
        return true;
    }
    // TEXTEDIT — the editor's close box / caret placement / raise.
    if crate::video::activity::press_route(x, y) {
        return true;
    }
    if quicklook::press_route(x, y) || crate::video::textedit::press_route(x, y) { // QUARRY3 (B413): a press on the Quick Look panel is swallowed
        return true;
    }
    let id = WIN.load(Ordering::Relaxed);
    if id == wm::WIN_NONE {
        return false;
    }
    match wm::hit_test(x, y) {
        Some((w, _, _)) if w == id => {}
        _ => return false,
    }
    if wm::close_box_hit(id, x, y) {
        serial_println!("[quarry] press close win={} at ({},{})", id, x, y);
        close();
        return true;
    }
    let Some(info) = wm::info(id) else {
        return false;
    };
    let scale = info.scale.max(1);
    // Panel -> source. A press above/left of the content is chrome; the router owns it.
    if x < info.x as i32 || y < info.y as i32 {
        return false;
    }
    let sx = (x as usize - info.x) / scale;
    let sy = (y as usize - info.y) / scale;
    if sx >= info.w || sy >= info.h {
        return false;
    }
    // The press is ours: raise so the operator's click also brings Quarry forward, exactly as the
    // router's own select arm would have.
    wm::focus_changed(OWNER);
    if removed_click() || wm::scroll_press(id, sx, sy) {
        return true; // UNPLUG (B703): a window over a removed volume closes on a click. SCROLLVIEW (B764): the list's gutter (page, thumb drag) is wm's
    }
    let act = {
        let mut guard = MODEL.lock();
        let Some(m) = guard.as_mut() else {
            return true;
        };
        // A press that hit no row still changed the pane focus (and therefore the selection ink),
        // and it is still CONSUMED — it moved window focus and must not be delivered to whatever
        // lies underneath. So the return carries only the DEFERRED work, never "was it mine".
        //
        // QUARRYCLICK — the before/after pair [`press_witness`] reads, taken inside the one lock the
        // press already holds so the reading cannot race a repaint or a second press.
        match q3_press(m, sx, sy) { Some(a) => a, None => { let _door = livedir::Door::raise(); press_and_witness(m, sx, sy).0 } } // NAVREAD (B834): content_press's navigations (tree press, list double-click) through the Door. QUARRY3 (B413): toolbar, path bar, sidebar, icon grid first
    };
    // Outside the lock, always: `run_act` may reach the ELF loader and the scheduler.
    run_act(act); dragdrop::arm_after_press(x, y, sx, sy); // DRAGDROP (B440): a single press on a list row / icon arms a drag (starts past the threshold)
    reap_jobs();
    repaint();
    true
}

/// QUARRYCLICK — **one line per press that landed inside Quarry's content**, and until this arc an
/// in-window press printed nothing at all on either arch. `census` fires on open and on `r`, the
/// launch path speaks only when it launches, and every navigation, expand, collapse and selection
/// was silent — so a capture could not tell a press Quarry HANDLED from a press Quarry never saw.
/// That is exactly the question rMBP flight 10 could not answer, and the reason it was read as
/// "nothing happened" rather than as "the router has no arm for this window".
///
/// **It reports the EFFECT, not an intention.** [`content_press`] has nine return points; a witness
/// at each would be nine chances to drift from what the model actually did. This reads the model on
/// both sides of the one call instead, so the outcome word is a measurement:
///
///  * `open kind=<png|elf|bin|text|unknown> handler=<facet|launch>` — the press produced deferred
///    work that leaves this window ([`Act::Open`], and FACET's image opener). The only outcome
///    that is read from the act rather than from the model, because it is the only one that has not
///    happened yet when this runs. QUARRYOPEN replaced the bare word `launch` here: flight 11's
///    operator, told only `kind=file -> select`, had no way to learn from the wire that the row
///    under the pointer was openable at all, let alone by what.
///  * `select (no handler for .TXT)` — the press was a DOUBLE-press that the window understood and
///    refused ([`Act::NoOpener`]). It says `select` because selecting is all the glass did, and the
///    parenthesis is what makes the glass and the wire agree. Before QUARRYOPEN this printed
///    `miss`, because the second press of a double-press changes no selection, no focus and no
///    cwd — the model diff read "nothing happened" for a gesture that was heard and answered.
///  * `cd` — the working directory MOVED. A tree row navigated, or a list row was opened into.
///  * `select` — no navigation, but the pane focus or one of the two selections changed.
///  * `miss` — the press was inside the surface and changed nothing: the path bar, the header row,
///    the dead space past the last row. Still consumed (it moved WINDOW focus), which is precisely
///    why it owes a line.
///
/// `row` is the selection of the pane the press left focused, which for every row press is the row
/// pressed; `kind` is `dir` for a tree row (the tree carries directories only), the list entry's own
/// [`NodeKind`] for a list row, and `none` where the press addressed no row.
fn press_witness(
    m: &Model,
    sx: usize,
    sy: usize,
    before: &(String, Pane, usize, usize),
    act: &Act,
) -> String {
    let (bcwd, bfocus, btree, blist) = before;
    let row = match m.focus {
        Pane::Tree => m.tree_sel,
        Pane::List => m.list_sel,
    };
    // QUARRYOPEN — an ACTIVATION names itself, through the one tail both gestures share. This
    // replaces the single word `launch`, which said nothing about WHAT was opened or by WHOM, and
    // it is the only branch read from the act rather than from the model for the reason the doc
    // above gives: it has not happened yet when this runs.
    let out = match act_tail(act) {
        Some(t) => t,
        None => String::from(if m.cwd != *bcwd {
            "cd"
        } else if m.focus != *bfocus || m.tree_sel != *btree || m.list_sel != *blist {
            "select"
        } else {
            "miss"
        }),
    };
    let kind = if out == "miss" {
        "none"
    } else {
        match m.focus {
            Pane::Tree => "dir",
            Pane::List => match m.list.get(row) {
                Some(e) if matches!(e.kind, NodeKind::Dir) => "dir",
                Some(_) => "file",
                None => "none",
            },
        }
    };
    serial_println!("[quarry] press at ({},{}) row={} kind={} -> {}", sx, sy, row, kind, out);
    out
}

/// QUARRYOPEN — **one press, witnessed**: the before/after pair, the press, and the line it owes,
/// as one seam.
///
/// It was three statements inside [`press_route`]'s lock. It is a function now because
/// [`open_selftest`] has to drive the EXACT path the click router drives — a fixture that called
/// [`content_press`] alone (which is what leg 11 of [`selftest_result`] does) proves the model's
/// decision and proves nothing at all about the words on the wire, and the words on the wire are
/// what flight 11 was read from. The returned `String` is the outcome the line carried, so the
/// fixture scores the sentence rather than a shape a reader hopes it has; [`press_route`] discards
/// it, because by then the line is already out.
///
/// Called with `MODEL` held, exactly as before — the pair must not race a repaint or a second press.
fn press_and_witness(m: &mut Model, sx: usize, sy: usize) -> (Act, String) {
    let before = (m.cwd.clone(), m.focus, m.tree_sel, m.list_sel);
    let a = content_press(m, sx, sy);
    let out = press_witness(m, sx, sy, &before, &a);
    (a, out)
}

/// Route a press already resolved to SOURCE coordinates. Split out from [`press_route`] so the
/// witness can drive it without a window table, and so the hit arithmetic reads beside the painter's.
///
/// Returns the work that must happen with the model lock RELEASED — [`Act::None`] for every gesture
/// that is purely a model change, which is all of them except opening a program.
fn content_press(m: &mut Model, sx: usize, sy: usize) -> Act {
    let g = m.geom;
    let row_h = g.row_h();
    let tp = g.tree_pane();
    let lp = g.list_pane();
    // QUARRYFONT — the toggle region is the MARKER's width, read from the same accessor the painter
    // draws the marker with, so the two cannot drift. It was `cell()` when the glyph cell and the
    // ornament grid were the same square; a 7 px advance is not the width of a 16 px triangle.
    let mark_w = g.mark_w();

    if tp.contains(sx, sy) {
        let ti = tp.inner();
        let tvis = m.tree_visible();
        m.focus = Pane::Tree;
        // SCROLLPANES (B777): the tree's gutter is wm's (`wm::scroll_press` in `press_route` pages and drags it).
        if sy < ti.y {
            return Act::None;
        }
        // `contains` tested the OUTER pane, so the bottom keyline row can land one past the last
        // viewport slot. Decline it rather than selecting a row the press did not visually address.
        let r = (sy - ti.y) / row_h;
        let i = m.tree_scroll + r;
        if r >= tvis || i >= m.tree.len() {
            return Act::None;
        }
        m.tree_sel = i; let (prev_ms, prev_row, prev_tree) = (m.click_ms, m.click_row, m.click_pane == Pane::Tree); // QUARRYLIVE (B494): the previous press, for the tree's double-click
        // The tree stamps the click too, so a press here followed by a press in the LIST can never
        // combine into a double-click. `is_double` tests the PANE as well as the row, and this is
        // what makes that test load-bearing rather than decorative.
        m.click_ms = crate::arch::ms();
        m.click_row = i;
        m.click_pane = Pane::Tree;
        // A press ON the disclosure marker toggles; anywhere else on the row navigates. The two
        // regions are derived from the SAME indent the painter used, so they cannot drift.
        let indent = ti.x + PAD() + m.tree[i].depth * mark_w;
        if sx >= indent && sx < indent + mark_w {
            if m.tree[i].expanded {
                m.collapse(i);
            } else {
                m.expand(i);
            }
        } else {
            let p = m.tree[i].path.clone();
            m.navigate(&p); livedir::tree_double(m, i, prev_ms, prev_row, prev_tree); // QUARRYLIVE (B494): Peter, flight 26 — a double-click on a tree row expands it
        }
        m.settle();
        return Act::None;
    }

    if lp.contains(sx, sy) {
        let li = lp.inner();
        let lvis = m.list_visible();
        let sb = m.list.len() > lvis;
        m.focus = Pane::List;
        let body_y = li.y + row_h;
        let _ = sb; // SCROLLVIEW (B764): the list's gutter is wm's (`wm::scroll_press` in `press_route` pages and drags it)
        if sy < body_y && columns::header_press(m, sx) { m.settle(); return Act::None; } // QUARRY2 (B336): a header press sorts by its column
        if sy < body_y {
            return Act::None; // the header is not a row
        }
        let r = (sy - body_y) / row_h;
        let i = m.list_scroll + r;
        if r >= lvis || i >= m.list.len() {
            // A press below the last row is still a press: it moved focus to this pane, and it must
            // NOT leave a stale click stamp behind that a later press on a row could pair with.
            m.click_ms = 0;
            m.settle();
            return Act::None;
        }
        // ── the double-click ────────────────────────────────────────────────────────────────────
        // Two presses, same pane, same ROW, inside DOUBLE_CLICK_MS. The row test is what makes this
        // a gesture rather than a timer: a rapid press on row 3 then row 4 is two selections, which
        // is what an operator scanning a list is doing, and it must never run anything.
        if livedir::press(m, sx, i) { m.click_ms = 0; m.settle(); return Act::None; } let now = crate::arch::ms(); // QUARRYLIVE (B494): a press on a folder row's triangle expands it in place
        let dbl = is_double(m.click_ms, now, m.click_row, i, m.click_pane == Pane::List);
        if dbl { ops::cancel_attr_edit(); } else if i == m.list_sel && m.click_pane == Pane::List && attrcols::press_cell(m, sx, i) { m.click_row = i; m.click_ms = now; m.settle(); return Act::None; } // ATTRCOLUMNS (B402): a press on the selected row's attribute cell edits it in place; a double-click opens instead
        m.list_sel = i;
        m.click_row = i;
        m.click_pane = Pane::List;
        // A consumed double-click RESETS the stamp rather than re-arming it, so three fast presses
        // are one double-click and one fresh single — never two overlapping activations of the row.
        m.click_ms = if dbl { 0 } else { now };
        m.settle();
        if dbl {
            let act = m.activate_row(i);
            m.settle();
            return act;
        }
        return Act::None;
    }
    Act::None
}

/// QSCROLL — what one wheel event did to the model, for the census and the repaint decision.
struct WheelHit {
    /// `"tree"` or `"list"` — the pane the POINTER was over, not the pane the keyboard is driving.
    pane: &'static str,
    /// The offset after the detents, and the largest offset that pane admits.
    scroll: usize,
    max: usize,
    /// False when the detents could not move the picture — the operator is already at a bound.
    moved: bool,
}

/// QSCROLL — apply `detents` of wheel to the pane under source-pixel `(sx, sy)`.
///
/// `None` means the pointer was inside Quarry's surface but over neither pane (the path bar), which
/// is still Quarry's pixel and still consumes the event — it simply scrolls nothing.
///
/// **The pane is chosen by the POINTER, not by `m.focus`.** That is the whole difference between a
/// wheel and an arrow key: `Up`/`Down` drive the pane the keyboard owns, and a wheel drives the pane
/// the hand is over. Resolved through the same [`Rect::contains`] calls on the same [`Geom`] accessor
/// that [`content_press`] uses one screen above, so the wheel and the press can never disagree about
/// where the divider is.
///
/// **The click grammar is untouched, deliberately and by omission.** This function writes no
/// `click_ms`, no `click_row` and no `click_pane`, produces no [`Act`], and acknowledges nothing on
/// the glass: a scroll is not a press, so it can neither complete a double-click nor break one that
/// is half-made. An operator who presses a row, scrolls, and presses the same row again inside
/// [`DOUBLE_CLICK_MS`] gets the launch they asked for — the wheel did not consume their stamp.
///
/// **What it DOES move is the selection, and only as far as the viewport's edge** — the same pull
/// [`content_press`]'s scrollbar-track arm applies, written the same way (`max` then `min`, never
/// `clamp`, which PANICS when a degenerate viewport makes `min > max`). One rule for both coarse
/// gestures rather than two, so `quarry.md` §4's standing invariant — the selection is always inside
/// the viewport — holds after a wheel exactly as it holds after a track page, and [`Model::settle`]
/// stays a fixed point rather than yanking the viewport back to a selection left off-screen.
fn wheel_scroll(m: &mut Model, sx: usize, sy: usize, detents: i32) -> Option<WheelHit> {
    wheel_scroll_view(m, sx, sy, detents, toolbar::view()) // QUARRYHOVER (B647): the view is a parameter so the fixture can wheel the Icons grid without latching a folder mode
}

/// QUARRYHOVER (B647): [`wheel_scroll`] with the list pane's view named — every scrolling pane under the pointer:
/// the SIDEBAR (SIDEBARWHEEL B792: its model, `sidebar::view`, stepped as wm steps it), the tree, the list (rows), the ICONS grid
/// (whole grid rows, `list_scroll` kept on a row boundary as `iconview::follow` keeps it; `settle` is not called
/// there because its row clamp is the List view's) and the Miller columns (MILLERWHEEL B798: the column under the pointer,
/// `millercols::view_at`, stepped as wm steps it — the focus pane's offset is the list's, another column's is its own).
fn wheel_scroll_view(m: &mut Model, sx: usize, sy: usize, detents: i32, view: toolbar::View) -> Option<WheelHit> {
    let g = m.geom;
    if sidebar::rect(&g).contains(sx, sy) {
        return Some(match sidebar::view(&g) {
            Some((v, _)) => {
                let line = v.line.max(1);
                let st = v.step(-(detents as isize).saturating_mul((WHEEL_ROWS * line) as isize)); // SIDEBARWHEEL (B792): wm's one model, the live wheel's ratio
                sidebar::set_scroll(st.off / line);
                WheelHit { pane: "sidebar", scroll: st.off / line, max: v.max_offset() / line, moved: st.moved != 0 }
            }
            None => WheelHit { pane: "sidebar", scroll: 0, max: 0, moved: false },
        });
    }
    let tree = g.tree_pane().contains(sx, sy);
    if !tree && !g.list_pane().contains(sx, sy) {
        return None;
    }
    if !tree && view == toolbar::View::Columns {
        return Some(match millercols::view_at(m, sx, sy) {
            Some((slot, v)) => {
                let line = v.line.max(1);
                let st = v.step(-(detents as isize).saturating_mul((WHEEL_ROWS * line) as isize)); // MILLERWHEEL (B798): wm's one model, the live wheel's ratio
                match slot {
                    None => list_pull(m, st.off / line),
                    Some(s) => millercols::col_set_top(m, s, st.off / line),
                }
                WheelHit { pane: "columns", scroll: st.off / line, max: v.max_offset() / line, moved: st.moved != 0 }
            }
            None => WheelHit { pane: "columns", scroll: 0, max: 0, moved: false },
        });
    }
    if !tree && view == toolbar::View::Icons {
        let (cols, vis) = iconview::grid(&g, g.list_pane().inner());
        let cols = cols.max(1);
        let len = m.list.len();
        let max_row = len.div_ceil(cols).saturating_sub(vis);
        let cur = (m.list_scroll / cols).min(max_row);
        let next = rows_step(cur, max_row, -(detents as isize)); // SCROLLPANES (B777): wm's one model, one grid row a detent
        grid_pull(m, next);
        return Some(WheelHit { pane: "icons", scroll: next, max: max_row, moved: next != cur });
    }
    let (len, vis, scroll) = if tree {
        (m.tree.len(), m.tree_visible(), m.tree_scroll)
    } else {
        (m.list.len(), m.list_visible(), m.list_scroll)
    };
    let max = scroll_max(len, vis);
    let next = wheel_next(scroll, max, detents); // SCROLLVIEW (B764) · SCROLLPANES (B777): tree and list step wm's one model (rows as its unit); the live wheel reaches `wm::scroll_wheel` first
    let lo = next;
    let hi = (next + vis).saturating_sub(1);
    if tree {
        m.tree_scroll = next;
        m.tree_sel = m.tree_sel.max(lo).min(hi);
    } else {
        m.list_scroll = next;
        m.list_sel = m.list_sel.max(lo).min(hi);
    }
    m.settle();
    Some(WheelHit { pane: if tree { "tree" } else { "list" }, scroll: next, max, moved: next != scroll })
}

/// QSCROLL — the `[qscroll]` census. Frames in which a detent reached a viewport, and how many of
/// those landed on a bound.
///
/// Two counters and not one, for WHEELZOOM's reason — the `[vugzoom] applied=`/`clamped=` split in
/// `user-vug`, made here in the same words: they answer different questions at a bench.
/// `applied` says the byte was decoded, routed, hit-tested to Quarry's window and moved the picture;
/// `clamped` says all of that happened and the range is spent, which is a working scroll at the end
/// of a directory rather than a dead one. Without the split those two are indistinguishable from
/// outside the machine, which is precisely the confusion the WHEEL arc's own `[wheel1]` census exists
/// to prevent one layer down.
static WHEEL_APPLIED: AtomicUsize = AtomicUsize::new(0);
static WHEEL_CLAMPED: AtomicUsize = AtomicUsize::new(0);

/// QSCROLL — one wheel event, routed to the viewport under the pointer. `true` when CONSUMED.
///
/// ### The seam, and why it is not a new one
///
/// This is reached from [`key_route`], which is reached from the ONE line
/// `arch/aarch64/syscall.rs::user_input_enqueue` already carries for the desktop furniture. That is
/// the single choke point every event bound for a focused window passes through — the same one the
/// WHEEL arc routes `INPUT_EV_WHEEL` through on its way to an EL0 ring, and therefore the same seam
/// `user-vug`'s WHEELZOOM consumer sits behind, one layer further out. **No routing file is touched
/// by this arc and no line is added to one**: `syscall.rs` is compiled into the knob-off
/// `kernel8.img`, where an added line breaks the byte-identity proof (PARITY.md §5.3), and a folded
/// call cannot carry a `cfg` of its own. `key_route` already receives the whole `pal::Event` rather
/// than a keycode, which is what makes the wheel arm free.
///
/// Its name therefore under-describes it, and that is a deliberate trade stated rather than hidden:
/// renaming the export would edit a line in the byte-identity-critical file for a noun, and this
/// arc will not spend that. `quarry.md` §14 records it.
///
/// ### Position, and the two things this deliberately does NOT do
///
/// A wheel event carries a delta and no coordinates, so the position is the system cursor's — read
/// exactly as `syscall.rs::click_pointer_pos` reads it for a button, from `pal::cursor::pos` against
/// the live panel. [`wm::hit_test`] then decides ownership, so a wheel over a window ABOVE Quarry is
/// that window's and a wheel over a PARKED Quarry reaches nothing (a row below `SHELL_Z` does not
/// composite and does not hit-test — the same construction that lets [`press_route`] skip the
/// [`on_glass`] guard the keyboard needs).
///
/// It does **not** call `wm::focus_changed`: a scroll is not a press, and raising a window under a
/// hand that is only turning a wheel would make the pointer's mere presence re-order the glass.
/// Quarry's own click grammar says a click SELECTS and acknowledges and focus stops nothing; the
/// wheel is quieter still — it selects nothing, acknowledges nothing, and starts nothing.
///
/// It also does **not** touch the model when nothing moved: a detent spent on a bound repaints
/// nothing, so an operator holding a flick against the end of a short directory costs one census
/// line and no `wm::present` at all.
fn wheel_route(delta: i8) -> bool {
    let id = WIN.load(Ordering::Relaxed);
    if id == wm::WIN_NONE || delta == 0 {
        return false;
    }
    // LOCKFIX — the panel geometry is read through the input path's ONE door
    // ([`crate::video::panel_info_nonblocking`]): masked, non-blocking, counted. A plain
    // `WRITER.lock()` here is the boot-8 wedge exactly as INWEDGE described it — this runs on the
    // preemptible `usb-pump` band (`route_input_to_active_el0` → `user_input_enqueue` →
    // `key_route`), on the core that also carries the kernel's IRQ-context printer, so a hold
    // preempted here leaves a lock the next masked acquirer on that core can never see released.
    //
    // A refusal DECLINES the event rather than consuming it. The wheel is not ours until the
    // pointer has been proven to be over our window, and without the panel geometry that question
    // cannot be asked; `false` is the same answer a wheel over any other window gets, so the event
    // falls through untouched rather than being swallowed on a lock race.
    let Some(i) = crate::video::panel_info_nonblocking() else {
        return false;
    };
    let (x, y) = crate::pal::cursor::pos(i.width as i32, i.height as i32);
    match wm::hit_test(x, y) {
        Some((w, _, _)) if w == id => {}
        _ => return false,
    }
    let Some(info) = wm::info(id) else {
        return false;
    };
    let scale = info.scale.max(1);
    // Panel -> source, exactly as `press_route` converts it. Above/left of the content is chrome.
    if x < info.x as i32 || y < info.y as i32 {
        return false;
    }
    let sx = (x as usize - info.x) / scale;
    let sy = (y as usize - info.y) / scale;
    if sx >= info.w || sy >= info.h {
        return false;
    }
    let hit = {
        let mut guard = MODEL.lock();
        // The window row can be closed by another core between the hit-test above and this lock —
        // `close()` swaps `WIN` and then takes `MODEL`. A `None` model is that race, arriving; the
        // event is still ours (the pixel was Quarry's when it was addressed) and is consumed rather
        // than delivered to whatever the close is about to reveal underneath.
        let Some(m) = guard.as_mut() else {
            return true;
        };
        wheel_scroll(m, sx, sy, delta as i32)
    };
    // Over Quarry but over neither pane — the path bar. Consumed, nothing scrolled, nothing said.
    let Some(h) = hit else {
        return true;
    };
    let (tag, n) = if h.moved {
        (" applied=", WHEEL_APPLIED.fetch_add(1, Ordering::Relaxed) + 1)
    } else {
        (" clamped=", WHEEL_CLAMPED.fetch_add(1, Ordering::Relaxed) + 1)
    };
    serial_println!(
        "[qscroll]{}{} pane={} detents={} rows={} scroll={}/{}",
        tag, n, h.pane, delta, WHEEL_ROWS, h.scroll, h.max
    );
    if h.moved {
        repaint();
    }
    true
}

// ── QUARRYHOVER (rmbp-ledger B647) — the hover line, on the desktop service pass ────────────────────────────────
// SETTINGSTABS (B623) left owed "the hover line in quarry/live.rs"; SETTINGSCRAFT (B630) built the shape for
// Settings: the pointer is READ on the service pass (`pal::cursor::pos`, as the dock's hover reads it — the motion
// itself is routed in the arch syscall files, which gain no line), de-duplicated against the last position, and
// the window repaints ONLY when the hovered row or control changed. Quarry takes the same shape: [`hover_poll`]
// rides `service()` beside `settings::hover_poll` (one folded line), [`hover_route`] resolves the panel pointer
// to a surface pixel through `wm::hit_test` + `wm::info` exactly as `press_route` does, and [`hover_at`] maps the
// pixel to a [`Hover`] through the SAME rects the press reads (`toolbar::layout`, `sidebar::rect`,
// `Geom::tree_pane` / `list_pane`), so what lights is what a press would hit. The painters draw it with the kit's
// face ([`hover_wash`] on a row; `toolbar::button`'s `draw::ControlState` tint). Census: [`HOVER_PAINTS`].

/// The last panel pointer the hover pass read (`x << 32 | y`; `u64::MAX` = read it afresh).
static LAST_PTR: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(u64::MAX);
/// Repaints the hover pass caused (one per crossing; the fixture's `repaints=`).
static HOVER_PAINTS: AtomicUsize = AtomicUsize::new(0);

/// What the pointer at surface pixel `(sx, sy)` is over. Pure over the model and the toolbar/sidebar statics.
/// Lock order: the caller holds `MODEL`; `toolbar::view` takes `TB`, `sidebar::row_at` takes `SIDE` (both below).
fn hover_at(m: &Model, sx: usize, sy: usize) -> Hover {
    let g = m.geom;
    let l = toolbar::layout(&g);
    for (k, r) in [l.back, l.fwd, l.list, l.icons, l.columns, l.search].iter().enumerate() {
        if r.contains(sx, sy) {
            return Hover::Tool(k as u8);
        }
    }
    if let Some(i) = sidebar::row_at(&g, sx, sy) {
        return Hover::Side(i);
    }
    let row_h = g.row_h();
    let tp = g.tree_pane();
    if tp.contains(sx, sy) {
        let ti = tp.inner();
        if sy >= ti.y {
            let r = (sy - ti.y) / row_h;
            let i = m.tree_scroll + r;
            if r < m.tree_visible() && i < m.tree.len() {
                return Hover::Tree(i);
            }
        }
        return Hover::None;
    }
    let lp = g.list_pane();
    if lp.contains(sx, sy) && m.err.is_none() && toolbar::view() == toolbar::View::List {
        let li = lp.inner();
        let body_y = li.y + row_h;
        let sb = if m.list.len() > m.list_visible() { SBW() } else { 0 };
        if sy >= body_y && sx < li.x + li.w - sb {
            let r = (sy - body_y) / row_h;
            let i = m.list_scroll + r;
            if r < m.list_visible() && i < m.list.len() {
                return Hover::List(i);
            }
        }
    }
    Hover::None
}

/// The pointer at panel `(x, y)`: light what it is over and repaint ONLY when that changed. A pointer outside the
/// window (or over a window above it) clears the light. Never consumes; returns whether a repaint happened.
pub fn hover_route(x: i32, y: i32) -> bool {
    let id = WIN.load(Ordering::Relaxed);
    if id == wm::WIN_NONE {
        return false;
    }
    let Some(info) = wm::info(id) else { return false };
    let inside = x >= info.x as i32 && y >= info.y as i32 && matches!(wm::hit_test(x, y), Some((w, _, _)) if w == id);
    let changed = {
        let mut guard = MODEL.lock();
        let Some(m) = guard.as_mut() else { return false };
        let h = if inside {
            let sc = info.scale.max(1);
            let (sx, sy) = ((x as usize - info.x) / sc, (y as usize - info.y) / sc);
            if sx < info.w && sy < info.h { hover_at(m, sx, sy) } else { Hover::None }
        } else {
            Hover::None
        };
        let c = m.hover != h;
        m.hover = h;
        c
    };
    let changed = changed | ops::menu_cross(); if changed { // F39MENUKEYSONE (B1123): the change test gains the open menu's lit item (QUARRY-MENU-HOVER-PASS; `|` so the crossing is always latched) (LINE-NEUTRAL)
        repaint();
        HOVER_PAINTS.fetch_add(1, Ordering::Relaxed);
    }
    changed
}

/// The hover pass: rides `service()` beside `settings::hover_poll`. A closed window costs one load; an unmoved
/// pointer one swap. Reads the cursor through the input path's one door (`panel_info_nonblocking`, LOCKFIX).
pub fn hover_poll() {
    if !is_open() {
        return;
    }
    let Some(i) = crate::video::panel_info_nonblocking() else { return };
    let (x, y) = crate::pal::cursor::pos(i.width as i32, i.height as i32);
    let k = ((x as u32 as u64) << 32) | y as u32 as u64;
    if LAST_PTR.swap(k, Ordering::Relaxed) == k {
        return;
    }
    hover_route(x, y);
}

/// The hovered row / control now (the fixture's read).
fn hover_now() -> Hover {
    MODEL.lock().as_ref().map_or(Hover::None, |m| m.hover)
}

/// `tests quarryhover` — through the LIVE window and the live pass: put the pointer (`pal::cursor::set_abs`, the
/// absolute report every HID tablet sends) over a tree row, a sidebar row and a toolbar button, run [`hover_poll`]
/// after each, read the hovered state and the repaint count (exactly one per crossing; a second poll with the
/// pointer still repaints nothing); then wheel every scrolling pane through [`wheel_scroll_view`] (tree, list,
/// sidebar, the Icons grid on the live model; COLUMNSHOVER B806: the Columns view over a synthetic folder with
/// children, [`probe_model`]'s 200 rows in `/`, the plan [Focus, Preview] read from no listing) and count the panes
/// that took the detent. The model's scroll and selection are put back, the pointer and the focus owner restored, a
/// window this fixture opened closed.
///
/// `:: QUARRYHOVER: rows=ok sidebar=ok toolbar=ok repaints=<n> wheel_panes=<n> -> PASS ::`
pub fn hover_selftest() {
    let saved_focus = wm::focus_asid();
    let was_open = is_open();
    if !was_open {
        open();
    }
    if !is_open() {
        wm::focus_changed(saved_focus);
        serial_println!(":: QUARRYHOVER: quarry declined to open — see the `[quarry] DECLINE reason=` line above (640x480 refuses by design) :: SKIP ::");
        return;
    }
    let id = WIN.load(Ordering::Relaxed);
    // QUARRYHOVERRAISE (B1100): Quarry in front for the drive — `tests` runs from the shell, whose rows `focus_changed(0)`
    // raised over Quarry (flight 39: `[wc-fv] focus shell z=80`, every put read `Hover::None`); the tail's
    // `wm::focus_changed(saved_focus)` puts the saved owner back in front.
    let raised = wm::raise_one(id);
    let Some(pi) = crate::video::panel_info_nonblocking() else {
        serial_println!(":: QUARRYHOVER: rows=FAIL sidebar=FAIL toolbar=FAIL repaints=0 wheel_panes=0 -> FAIL :: reason=no-geometry ::");
        return;
    };
    let (pw, ph) = (pi.width as i32, pi.height as i32);
    let home = crate::pal::cursor::pos(pw, ph);
    // The three targets, in surface px: the first tree row, the first sidebar row below its header (Home), the
    // List button — each at its centre, so the absolute report's rounding (<= 1 px) cannot miss. Each is read when it is
    // driven: a window opened a moment ago takes its font and its place after the open. The tree starts at its first row,
    // whatever folder the window opened on.
    let Some(scroll0) = MODEL.lock().as_mut().map(|m| core::mem::take(&mut m.tree_scroll)) else { return };
    let put = |what: usize| {
        let g = MODEL.lock().as_ref().map(|m| m.geom);
        let (Some(g), Some(info)) = (g, wm::info(id)) else { return ('-', false) };
        let ti = g.tree_pane().inner();
        let sr = sidebar::rect(&g);
        let l = toolbar::layout(&g).list;
        let (sx, sy) = match what {
            0 => (ti.x + ti.w / 2, ti.y + g.row_h() / 2),
            1 => (sr.x + sr.w / 2, sr.y + g.ts + g.row_h() + g.row_h() / 2),
            _ => (l.x + l.w / 2, l.y + l.h / 2),
        };
        let sc = info.scale.max(1);
        let (px, py) = ((info.x + sx * sc) as i64, (info.y + sy * sc) as i64);
        // `set_abs` maps `ax * w / 32767` (floored): round the report UP so the pointer lands on or 1 px past the target.
        let ax = ((px * 32767 + pw as i64 - 1) / pw as i64) as i32;
        let ay = ((py * 32767 + ph as i64 - 1) / ph as i64) as i32;
        // QUARRYHOVERRAISE (B1100): what lies over the target before the poll (`q` Quarry, `o` another window, `-` none)
        // and whether the pointer landed within 1 px of it — the witness names a covered target, not only its None.
        let cover = match wm::hit_test(px as i32, py as i32) { Some((w, _, _)) if w == id => 'q', Some(_) => 'o', None => '-' };
        crate::pal::cursor::set_abs(ax, ay, pw, ph);
        let (cx, cy) = crate::pal::cursor::pos(pw, ph);
        let landed = (cx as i64 - px).abs() <= 1 && (cy as i64 - py).abs() <= 1;
        hover_poll();
        (cover, landed)
    };
    let paints = || HOVER_PAINTS.load(Ordering::Relaxed);
    LAST_PTR.store(u64::MAX, Ordering::Relaxed);
    hover_poll(); // what the pointer lay on before: not counted
    let p0 = paints();
    let c1 = put(0);
    let h1 = hover_now();
    let p1 = paints();
    hover_poll(); // the pointer did not move: no repaint
    let p1b = paints();
    let c2 = put(1);
    let h2 = hover_now();
    let p2 = paints();
    let c3 = put(2);
    let h3 = hover_now();
    let p3 = paints();
    let rows_ok = h1 == Hover::Tree(0) && p1 - p0 == 1 && p1b == p1;
    let side_ok = h2 == Hover::Side(1) && p2 - p1 == 1;
    let tool_ok = h3 == Hover::Tool(2) && p3 - p2 == 1;
    // The wheel, over every scrolling pane, on the live model (its offsets put back afterwards).
    let (wheel_panes, wheel_hits) = {
        let mut guard = MODEL.lock();
        let Some(m) = guard.as_mut() else { return };
        let g = m.geom;
        let ti = g.tree_pane().inner();
        let li = g.list_pane().inner();
        let sr = sidebar::rect(&g);
        let saved = (m.tree_sel, m.list_scroll, m.list_sel, sidebar::scroll());
        let list_pt = (li.x + li.w / 2, li.y + g.row_h() + g.row_h() / 2);
        let legs: [(&str, (usize, usize), toolbar::View); 4] = [
            ("tree", (ti.x + ti.w / 2, ti.y + g.row_h() / 2), toolbar::View::List),
            ("list", list_pt, toolbar::View::List),
            ("sidebar", (sr.x + sr.w / 2, sr.y + sr.h / 2), toolbar::View::List),
            ("icons", list_pt, toolbar::View::Icons),
        ];
        let mut n = 0usize;
        let mut names: Vec<String> = Vec::new();
        // One leg: a detent over `(sx, sy)` with the list pane's view `v`, counted when the pane named took it.
        let mut leg = |m: &mut Model, name: &str, (sx, sy): (usize, usize), v: toolbar::View| match wheel_scroll_view(m, sx, sy, -1, v) {
            Some(h) if h.pane == name => { n += 1; names.push(alloc::format!("{}:{}/{}{}", h.pane, h.scroll, h.max, if h.moved { "" } else { "=" })); }
            Some(h) => names.push(alloc::format!("{}->{}", name, h.pane)),
            None => names.push(alloc::format!("{}:none", name)),
        };
        for (name, pt, v) in legs.iter() {
            leg(m, *name, *pt, *v);
        }
        // COLUMNSHOVER (B806): the Columns leg over `tests scrollview`'s synthetic folder (200 files in `/`: no
        // ancestor, the selection a file, so the plan reads no listing; the cache only under the mark), the point
        // the focus column's row 1 (the column sits at the list pane's left edge, `millercols::lay`).
        {
            let _paint = columns::PaintMark::new();
            match probe_model(200, false, "/") {
                Some(mut pm) => {
                    let pg = pm.geom;
                    let pli = pg.list_pane().inner();
                    let pt = (pli.x + millercols::col_w(&pg).min(pli.w) / 2, pli.y + pg.row_h() + pg.row_h() / 2);
                    leg(&mut pm, "columns", pt, toolbar::View::Columns);
                }
                None => names.push(String::from("columns:no-geometry")),
            }
        }
        m.tree_scroll = scroll0;
        m.tree_sel = saved.0;
        m.list_scroll = saved.1;
        m.list_sel = saved.2;
        sidebar::set_scroll(saved.3);
        (n, names.join(","))
    };
    // Put the pointer back where it was (the same report; <= 1 px), clear the light, restore the focus owner.
    let (hx, hy) = home;
    crate::pal::cursor::set_abs(((hx as i64 * 32767 + pw as i64 - 1) / pw as i64) as i32, ((hy as i64 * 32767 + ph as i64 - 1) / ph as i64) as i32, pw, ph);
    hover_poll();
    if !was_open {
        close();
    } else {
        repaint();
    }
    wm::focus_changed(saved_focus);
    let ok = rows_ok && side_ok && tool_ok && wheel_panes == 5;
    let w = |b: bool| if b { "ok" } else { "FAIL" };
    let landed = [c1.1, c2.1, c3.1].iter().filter(|&&b| b).count(); // QUARRYHOVERRAISE (B1100)
    serial_println!("[quarryhover] seen tree={:?} sidebar={:?} toolbar={:?} paints={},{},{},{} idle_repaint={} wheel={} drive=synthetic cover={}{}{} landed={}/3", h1, h2, h3, p0, p1, p2, p3, p1b - p1, wheel_hits, c1.0, c2.0, c3.0, landed);
    serial_println!(
        ":: QUARRYHOVER: rows={} sidebar={} toolbar={} repaints={} wheel_panes={} drive=synthetic raised={} -> {} ::",
        w(rows_ok), w(side_ok), w(tool_ok), p3 - p0, wheel_panes, if raised { "ok" } else { "no" }, if ok { "PASS" } else { "FAIL" }
    );
}

// ── The dock's request seam ─────────────────────────────────────────────────────────────────────

/// Latched by `video::dock`'s pinned tile; drained by whoever services the desktop.
static REOPEN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Ask for Quarry to be (re)opened. Called from the dock's press arm, which runs inside the input
/// drain and must not do disk I/O; the latch defers the directory read to [`service`].
pub fn request_open() {
    REOPEN.store(true, Ordering::Release);
}

/// Consume a pending open request. Idempotent, and safe to call every pass: a quiet pass is one
/// relaxed load.
pub fn service() {
    // SMALLFIX10 (B539 item 3): each drain below runs under its own NESTED loginrender stamp (inside the render
    // pass's `quarry` stamp, main.rs `console_launch_drain`), so a long one is named on the `[lag] stall` line and
    // in `:: LOGINRENDER: … worst_what=` as `quarry.<part>` — flight 31 said only `quarry:225`. Inert off the
    // render task and off x86+wc (`loginrender::stamp`). The ORDER of the drains is unchanged.
    use crate::video::loginrender as lr;
    {
        let _s = lr::stamp(lr::W_Q_OPEN);
        reap_jobs();
        if REOPEN.swap(false, Ordering::AcqRel) {
            open();
        }
    }
    // FACET — the viewer's latch drains HERE, and it needs no drain site of its own for the reason
    // its press routing needs no router arm: this function is ALREADY called from both places this
    // desktop services furniture (`main.rs`'s Orin render pass and `arch/aarch64/syscall.rs`'s
    // strip-press arm), and neither file may gain a line. A quiet pass costs one uncontended lock.
    // FILEVIEW — the text viewer's latch drains on the same pass, for the same reason.
    {
        let _s = lr::stamp(lr::W_Q_VIEWERS);
        #[cfg(feature = "facet")]
        crate::video::facet::service();
        crate::video::fileview::service();
        crate::video::mediakeys::service(); // STRIACUT (SR10301): a latched media key, to the program that plays
    }
    {
        let _s = lr::stamp(lr::W_Q_SETTINGS);
        crate::video::settings::service(); crate::video::settings::hover_poll(); hover_poll(); // SCROLLVIEW (B764): the thumb drag and the bar's hide are serviced by each desktop's render pass (SCROLLSERVICEWC B797 x86, PIRENDERSCROLL SR181 aarch64), never here; SCROLLSERVICEWC (B797): x86's one caller is the render pass (main.rs `x86_render_service`, after `console_launch_drain`), so this x86 call is deleted. // QUARRYHOVER (B647): Quarry's hover pass beside Settings', same shape (line-neutral, code before the comment). SETTINGSCRAFT (B630): the Settings window's hover + pressed-face pass (reads the cursor like the dock's hover; repaints only when the pointer crosses a control). Folded, line-neutral: code before the comment.
    }
    {
        let _s = lr::stamp(lr::W_Q_FONT);
        crate::video::text::service();
        crate::video::metrics::ignite(); // UIMETRICS (B372): the furniture's runtime asserts on the latched metrics + `[ui] metrics`, once, on the first desktop service pass
    }
    // TEXTEDIT — the editor's latch drains on the same pass.
    {
        let _s = lr::stamp(lr::W_Q_VIEWERS);
        crate::video::textedit::service();
    }
    // ACTIVITY (R75) — the once-a-second census repaint rides the same pass.
    {
        let _s = lr::stamp(lr::W_Q_ACTIVITY);
        crate::video::activity::service();
    }
    // KERNELFONT2 (B363) M4 — the faces loaded or were restyled since the last pass: every kernel window that caches
    // its own pixels repaints once (the login screen, Quarry, Settings, Activity, the viewer/editor, the installer)
    // and the console repaints its screenful from its cell store. See `font_repaint_pass` at this file's tail.
    {
        let _s = lr::stamp(lr::W_Q_FONT);
        font_repaint_pass();
    }
    let _s = lr::stamp(lr::W_Q_PANES);
    #[cfg(feature = "unafs")]
    jobs_status_service(); // JOBSUI (B511): the counts replace `scanning...` the pass the scan lands
    quicklook::service(); toolbar::service(); columns::service(); openwith::service(); livedir::service(); // QUARRY3 (B413): the Quick Look panel renders here (I/O); QUARRY2 (B336): the latched column-width / sort preference write
}

// ── The witness ─────────────────────────────────────────────────────────────────────────────────

/// QUARRY — the arch-neutral, disk-free proof of the parts an operator cannot photograph: the scroll
/// arithmetic, the geometry accessor, the tree splice, and the press-to-row mapping.
///
/// Every leg is a pure function over synthetic input, so it runs identically on both arches and needs
/// no panel, no volume and no window table. `Err(reason)` names the first failing claim; the caller
/// prints one `:: QUARRY: … :: PASS ::` / `:: FAIL ::` line.
#[cfg(feature = "witness")]
pub fn selftest_result() -> Result<(usize, usize), &'static str> {
    // ── leg 1: geometry — floors decline, and both bench panels resolve ──────────────────────────
    if geometry(200, 200).is_some() {
        return Err("geometry admitted a panel below the floor");
    }
    let sz = crate::video::metrics::size; // UIMETRICS: the hypothetical panels are LOGICAL ones at this boot's dpi scale
    let small = geometry(sz(640), sz(480)).ok_or("geometry declined 640x480")?;
    let bench = geometry(sz(1920), sz(1200)).ok_or("geometry declined 1920x1200")?;
    if small.ts != crate::ui::px(1) || bench.ts != crate::ui::px(2) {
        return Err("ornament scale did not follow the panel");
    }
    // QUARRYFONT — the panel predicate now answers a FACE, and the leg that used to pin the
    // replication factor pins that instead. Both claims are kept: `ts` is still the ornament unit.
    if small.face != crate::video::metrics::native_face(crate::video::text::Face::Body) || bench.face != crate::video::text::Face::Chrome {
        return Err("text face did not follow the panel");
    }
    // The two units are genuinely different numbers now — a doubled 1-bit cell was square and a
    // proportional face is not — so the split is asserted rather than assumed.
    if bench.cell_w() == 0 || bench.cell_h() == 0 || bench.mark_w() != BASE_CELL * bench.ts {
        return Err("geometry's glyph and ornament units disagree");
    }
    if small.w > sz(640) || small.h > sz(480) || bench.w > CEIL_W() || bench.h > CEIL_H() {
        return Err("surface exceeded its panel or its ceiling");
    }
    // The two panes must tile the surface exactly, with one pixel of divider and nothing over.
    for g in [small, bench] {
        let (tp, lp) = (g.tree_pane(), g.list_pane());
        if tp.x + tp.w + 1 != lp.x || lp.x + lp.w != g.w {
            return Err("panes do not tile the surface");
        }
        if tp.y != g.bar_h() + sidebar::h(&g) || tp.y + tp.h != g.h || lp.y != g.bar_h() || lp.h != g.h - g.bar_h() { // QUARRY3 (B413): the sidebar takes the tree pane's top
            return Err("panes do not fill below the path bar");
        }
    }

    // ── leg 2: scroll_follow — clamped above, and the selection always visible ────────────────────
    if scroll_follow(999, 0, 10, 4) != 0 {
        return Err("scroll not clamped to the top for a leading selection");
    }
    if scroll_follow(0, 9, 10, 4) != 6 {
        return Err("scroll did not follow the selection to the tail");
    }
    if scroll_follow(99, 5, 10, 4) != 5 {
        return Err("scroll_max not honoured");
    }
    if scroll_follow(3, 3, 3, 8) != 0 {
        return Err("a list shorter than the viewport must not scroll");
    }
    for len in [0usize, 1, 7, 64, 1000] {
        for vis in [1usize, 3, 10] {
            for sel in [0usize, 1, len / 2, len.saturating_sub(1)] {
                // Only IN-RANGE selections: `Model::settle` clamps `sel` to `len - 1` before any
                // scroll is computed, so `sel >= len` is a state the model cannot be in — and the
                // first cut of this sweep asserted it anyway and failed itself on `len=1, sel=1`.
                // That is the witness working: the claim was wrong, not the function.
                if len > 0 && sel >= len {
                    continue;
                }
                let s = scroll_follow(0, sel, len, vis);
                if s > scroll_max(len, vis) {
                    return Err("scroll_follow exceeded scroll_max");
                }
                if len > 0 && (sel < s || sel >= s + vis) {
                    return Err("scroll_follow left the selection off screen");
                }
            }
        }
    }

    // ── leg 3 (thumb) retired — SIDEBARWHEEL (B792): wm's `ScrollView::thumb` is the one thumb (`tests scrollview` thumb=)

    // ── leg 4: the tree splice — expand/collapse is an exact inverse ──────────────────────────────
    // Driven against a hand-built model rather than a volume, so the leg is honest on a machine with
    // no disk (QEMU raspi4b has no USB stick and x86 has no mount table at all).
    let mut m = Model {
        geom: small,
        hover: Hover::None,
        tree: Vec::new(),
        tree_sel: 0,
        tree_scroll: 0,
        cwd: String::from("/"),
        list: Vec::new(),
        list_truncated: false,
        list_sel: 0,
        list_scroll: 0,
        focus: Pane::Tree,
        err: None,
        mounts: Vec::new(),
        cache: Vec::new(),
        cache_gen: 0,
        reads: 0,
        hits: 0,
        read_cycles: 0,
        click_ms: 0,
        click_row: 0,
        click_pane: Pane::List,
        status: None,
    };
    m.tree.push(TreeRow { path: String::from("/"), name: String::from("/"), depth: 0, expanded: false });
    m.tree.push(TreeRow { path: String::from("/boot"), name: String::from("fat"), depth: 0, expanded: false });
    let before = m.tree.len();
    // Splice a synthetic level under row 0 the way `expand` would, then prove `collapse` removes
    // exactly it — the property a hand-rolled index walk gets wrong when a sibling follows.
    m.tree[0].expanded = true;
    for k in 0..3 {
        m.tree.insert(
            1 + k,
            TreeRow {
                path: alloc::format!("/k{}", k),
                name: alloc::format!("k{}", k),
                depth: 1,
                expanded: false,
            },
        );
    }
    if m.subtree_len(0) != 3 {
        return Err("subtree_len did not stop at the sibling");
    }
    // The SELECTION follows the rows. Select the later sibling (`/boot`, now at index 4) and prove the
    // collapse leaves the highlight ON IT rather than dragging it back onto the row that closed — the
    // defect a bare `sel > i` test has, and the reason the arithmetic below has three cases.
    m.tree_sel = 4;
    m.collapse(0);
    if m.tree.len() != before || m.tree[1].path != "/boot" {
        return Err("collapse did not restore the tree exactly");
    }
    if m.tree_sel != 1 || m.tree[m.tree_sel].path != "/boot" {
        return Err("collapse moved the selection off the sibling it was on");
    }
    // And a selection INSIDE the subtree has nowhere to go but the row that closed over it. Spliced
    // by hand again, deliberately: calling `expand` here would reach `collect`, and the whole point of
    // this leg is that it is DISK-FREE and therefore honest on a machine with no volume at all.
    m.tree[0].expanded = true;
    for k in 0..2 {
        m.tree.insert(
            1 + k,
            TreeRow {
                path: alloc::format!("/j{}", k),
                name: alloc::format!("j{}", k),
                depth: 1,
                expanded: false,
            },
        );
    }
    m.tree_sel = 2;
    m.collapse(0);
    if m.tree_sel != 0 {
        return Err("collapse did not bring an inside-the-subtree selection to the closing row");
    }

    // ── leg 5: press-to-row — the painter's arithmetic, read backwards ────────────────────────────
    // A press on the first tree row must select row `tree_scroll + 0`, and one row_h lower must select
    // the next. This is the crispywire law's testable half: painter and router share one accessor.
    m.tree[0].expanded = false;
    m.tree_scroll = 0;
    let ti = small.tree_pane().inner();
    let picked_first = {
        let r = (ti.y + 1 - ti.y) / small.row_h();
        m.tree_scroll + r
    };
    let picked_second = {
        let r = (ti.y + small.row_h() + 1 - ti.y) / small.row_h();
        m.tree_scroll + r
    };
    if picked_first != 0 || picked_second != 1 {
        return Err("press-to-row did not invert the painter's row layout");
    }
    // And the same for the list pane, whose body starts one row below its inner top (the header).
    let li = small.list_pane().inner();
    let body_y = li.y + small.row_h();
    if (body_y + small.row_h() - body_y) / small.row_h() != 1 {
        return Err("list press-to-row did not clear the header");
    }

    // ── leg 6: the duplicate-root rule — the `/boot`-listed-twice fix, as a property ───────────────
    // `prefix_claims` first, because `root_prefixes` is only as good as the boundary rule under it.
    if !prefix_claims("/", "/boot") || !prefix_claims("/usb", "/usb/a") || !prefix_claims("/usb", "/usb") {
        return Err("prefix_claims failed to claim a path its prefix owns");
    }
    if prefix_claims("/usb", "/usbfoo") || prefix_claims("/boot", "/") || prefix_claims("/boot", "/usb") {
        return Err("prefix_claims claimed a path across a name boundary");
    }
    // THE DEFECT, in one assertion: this is exactly the live mount table of a Pi with a stick in it,
    // and v1 turned it into three depth-0 rows, two of which the expanded `/` then repeated.
    let live: Vec<String> =
        alloc::vec![String::from("/"), String::from("/boot"), String::from("/usb")];
    let rooted = root_prefixes(&live);
    if rooted.len() != 1 || rooted[0] != "/" {
        return Err("root_prefixes did not reduce a rooted namespace to its single root");
    }
    // Idempotent and order-independent — a rule applied twice, or to a differently-sorted table,
    // must not answer differently.
    if root_prefixes(&rooted) != rooted {
        return Err("root_prefixes is not idempotent");
    }
    let shuffled: Vec<String> =
        alloc::vec![String::from("/usb"), String::from("/"), String::from("/boot")];
    if root_prefixes(&shuffled) != rooted {
        return Err("root_prefixes depends on the order of the mount table");
    }
    // …and it must not HIDE a volume on a table with no root mount, which is the failure mode the
    // lazy fix ("just drop everything but `/`") would have had on an arch that has not adopted the
    // VFS root, or on a namespace assembled from peers.
    let rootless: Vec<String> = alloc::vec![String::from("/boot"), String::from("/usb")];
    if root_prefixes(&rootless).len() != 2 {
        return Err("root_prefixes hid a volume on a table with no root mount");
    }
    // The boundary case: `/usb` does not claim `/usbfoo`, so both are roots.
    let boundary: Vec<String> = alloc::vec![String::from("/usb"), String::from("/usbfoo")];
    if root_prefixes(&boundary).len() != 2 {
        return Err("root_prefixes dropped a sibling that only shares a name prefix");
    }

    // ── leg 7: the list-side name dedupe ─────────────────────────────────────────────────────────
    let mut rows = alloc::vec![
        DirEnt { name: String::from("fat"), kind: NodeKind::Dir, size: 0, mtime: None },
        DirEnt { name: String::from("fat"), kind: NodeKind::Dir, size: 0, mtime: None },
        DirEnt { name: String::from("VUG.ELF"), kind: NodeKind::File, size: 12568, mtime: None },
    ];
    dedupe_by_name(&mut rows);
    if rows.len() != 2 || rows[0].name != "fat" || rows[1].name != "VUG.ELF" {
        return Err("dedupe_by_name did not keep exactly the first of each name, in order");
    }

    // ── leg 8: launchability — the routing test, and what it must NOT claim ───────────────────────
    // The four names on Peter's card, plus the case forms, plus the two shapes that must be refused.
    for yes in ["VUG.ELF", "vug.elf", "Vug.Elf", "STAT.ELF", "HELLO.BIN", "midden.bin"] {
        if !is_executable(yes) {
            return Err("is_executable refused a program the loader accepts");
        }
    }
    for no in ["KERNEL8.IMG", "CONFIG.TXT", "SRC.TGZ", "START4.ELF.BAK", ".ELF", ".BIN", "ELF", ""] {
        if is_executable(no) {
            return Err("is_executable claimed a file the loader was never offered");
        }
    }

    // ── leg 9: the double-click predicate ────────────────────────────────────────────────────────
    if !is_double(100, 100 + DOUBLE_CLICK_MS, 3, 3, true) {
        return Err("is_double refused two presses exactly at the window");
    }
    if is_double(100, 101 + DOUBLE_CLICK_MS, 3, 3, true) {
        return Err("is_double accepted two presses past the window");
    }
    if is_double(100, 200, 3, 4, true) {
        return Err("is_double paired presses on different rows");
    }
    if is_double(100, 200, 3, 3, false) {
        return Err("is_double paired presses in different panes");
    }
    // The guard that matters on a board whose CNTFRQ reads 0 (and on the first press of any boot):
    // a zero clock must NEVER read as a double-click, or the first click of the session launches.
    if is_double(0, 0, 0, 0, true) || is_double(0, 200, 3, 3, true) || is_double(100, 0, 3, 3, true) {
        return Err("is_double armed on a zero clock — the first press of a boot would launch");
    }
    // Monotonic-only: a clock that went backwards is not a 4-billion-ms-fast double-click.
    if is_double(500, 100, 3, 3, true) {
        return Err("is_double accepted a backwards clock");
    }

    // ── leg 10: the cache — hit/miss accounting and its bound ────────────────────────────────────
    // Driven against the model's OWN cache rather than through `collect_cached` (which would reach
    // the seam and therefore a volume this machine may not have), because what is being proven is
    // the eviction bound and the generation reset, both of which are pure. The read path itself is
    // proven at the bench by the `[quarry] … cost reads=/hits=` line.
    m.cache.clear();
    for k in 0..(MAX_CACHE + 4) {
        if m.cache.len() >= MAX_CACHE {
            m.cache.remove(0);
        }
        m.cache.push(CacheEnt { path: alloc::format!("/p{}", k), is_dir: true, rows: Vec::new(), err: None });
    }
    if m.cache.len() != MAX_CACHE {
        return Err("the directory cache grew past its bound");
    }
    // FIFO: the OLDEST paths are the ones gone, and the newest is still there.
    if m.cache.iter().any(|e| e.path == "/p0") || !m.cache.iter().any(|e| e.path == "/p19") {
        return Err("the directory cache did not evict oldest-first");
    }

    // ── leg 11: the launch gesture, END TO END through the real router ───────────────────────────
    // Legs 8 and 9 prove the two predicates in isolation; this proves the WIRING — that two presses
    // at a real pixel, through the same `content_press` the click router calls, produce an
    // `Act::Launch` naming the right absolute path. Everything downstream of that `Act` is `bg`'s
    // own already-witnessed machinery (`spawn_user_image_bg`, exercised on every boot by the BGRUN
    // fixtures), so this leg deliberately stops at the DECISION: a fixture that actually spawned a
    // program would perturb the very window table the rest of this battery asserts exact pixels of.
    //
    // Disk-free, exactly as leg 4's tree is: the list is hand-built, so the leg is honest on a
    // machine with no volume at all.
    m.cache.clear();
    m.cwd = String::from("/apps");
    m.list = alloc::vec![
        DirEnt { name: String::from("VUG.ELF"), kind: NodeKind::File, size: 12568, mtime: None },
        DirEnt { name: String::from("CONFIG.TXT"), kind: NodeKind::File, size: 842, mtime: None },
    ];
    m.list_scroll = 0;
    m.list_sel = 0;
    m.click_ms = 0;
    m.focus = Pane::Tree;
    // The first BODY row of the list pane, derived the way the PAINTER derives it — inner top plus
    // one row for the pinned header, plus a pixel to land inside the row rather than on its edge.
    let lin = small.list_pane().inner();
    let px_x = lin.x + PAD() + 1;
    let row0_y = lin.y + small.row_h() + 1;
    let row1_y = row0_y + small.row_h();
    // A zero clock is a legitimate state (`CNTFRQ_EL0` unset), and on such a machine the guard in
    // `is_double` must SUPPRESS the gesture rather than fire it on the first press. Both branches
    // are asserted, so this leg is a real claim on every board rather than on some of them.
    let clock_live = crate::arch::ms() != 0;
    if !matches!(content_press(&mut m, px_x, row0_y), Act::None) {
        return Err("a first press launched something");
    }
    if m.list_sel != 0 || m.focus != Pane::List {
        return Err("a list press did not select its row and focus its pane");
    }
    match (content_press(&mut m, px_x, row0_y), clock_live) {
        (Act::Open { opener, path: p, .. }, true) if opener == "launch" => {
            if p != "/apps/VUG.ELF" {
                return Err("the double-click launched the wrong path");
            }
        }
        (Act::None, false) => {} // the zero-clock guard, doing exactly its job
        (_, true) => return Err("a double-click on a program did not ask for a launch"),
        (_, false) => return Err("a double-click fired on a zero clock"),
    }
    // The stamp RESET: a third rapid press must be a fresh single, never a second activation.
    if !matches!(content_press(&mut m, px_x, row0_y), Act::None) {
        return Err("a third rapid press re-activated the row");
    }
    // Two presses on DIFFERENT rows are two selections and must open nothing — the property that
    // makes this a gesture rather than a timer.
    m.click_ms = 0;
    let _ = content_press(&mut m, px_x, row0_y);
    if !matches!(content_press(&mut m, px_x, row1_y), Act::None) {
        return Err("presses on two different rows were paired into a double-click");
    }
    // …and a double-click on a NON-program is honest rather than silent.
    m.click_ms = 0;
    let _ = content_press(&mut m, px_x, row1_y);
    match (content_press(&mut m, px_x, row1_y), clock_live) {
        (Act::Open { opener, path: p, .. }, true) if opener == "textedit" || opener == "fileview" => {
            if p != "/apps/CONFIG.TXT" {
                return Err("the text double-click named the wrong path");
            }
        }
        (Act::None, false) => {}
        (_, true) => return Err("a double-click on a text document did not ask the viewer"),
        (_, false) => return Err("a document double-click fired on a zero clock"),
    }

    // ── leg 12: the WHEEL (QSCROLL), through the same `wheel_scroll` the router calls ─────────────
    // Leg 2 proves the offset arithmetic and leg 5 proves the press-to-pane mapping; this proves the
    // GESTURE — that a detent delivered at a real pixel moves the viewport under the POINTER, in the
    // conventional direction, stops exactly at both bounds, and leaves the click grammar alone.
    //
    // It stops at `wheel_scroll` for leg 11's reason, restated because it is the same boundary:
    // everything above it in [`wheel_route`] is the cursor read, `wm::hit_test` and the panel->source
    // conversion that [`press_route`] already performs identically, and a fixture that built a window
    // to hit-test would perturb the very window table the rest of this battery asserts exact pixels
    // of. Below it is arithmetic, and the arithmetic is what a QEMU with no HID at all can prove.
    let tvis = m.tree_visible();
    let lvis = m.list_visible();
    if tvis == 0 || lvis == 0 {
        return Err("a 640x480 pane held no rows — the wheel leg would be vacuous");
    }
    // Both panes deliberately overflow their viewport, so every clamp below is a real bound.
    m.tree = Vec::new();
    for i in 0..(tvis * 3) {
        m.tree.push(TreeRow {
            path: alloc::format!("/t{}", i),
            name: alloc::format!("t{}", i),
            depth: 0,
            expanded: false,
        });
    }
    m.list = Vec::new();
    for i in 0..(lvis * 3) {
        m.list.push(DirEnt {
            name: alloc::format!("F{}.BIN", i),
            kind: NodeKind::File,
            size: 16,
            mtime: None,
        });
    }
    m.tree_sel = 0;
    m.tree_scroll = 0;
    m.list_sel = 0;
    m.list_scroll = 0;
    m.settle();
    let tin = small.tree_pane().inner();
    let (tree_x, tree_y) = (tin.x + PAD() + 1, tin.y + 1);
    let (list_x, list_y) = (px_x, row0_y);
    let lmax = scroll_max(m.list.len(), lvis);
    let tmax = scroll_max(m.tree.len(), tvis);

    // One detent TOWARD the operator scrolls the list DOWN by exactly `WHEEL_ROWS`, and touches the
    // pane the pointer is NOT over not at all.
    match wheel_scroll(&mut m, list_x, list_y, -1) {
        Some(h) if h.pane == "list" && h.moved && h.scroll == WHEEL_ROWS && h.max == lmax => {}
        _ => return Err("a detent over the list pane did not scroll it by WHEEL_ROWS"),
    }
    if m.tree_scroll != 0 {
        return Err("a wheel over the list moved the tree's viewport");
    }
    // …and one detent AWAY from the operator puts it back. The direction convention is the same sign
    // `user-vug`'s WHEELZOOM reads off the same `pal::Event::Wheel(i8)`.
    match wheel_scroll(&mut m, list_x, list_y, 1) {
        Some(h) if h.moved && h.scroll == 0 => {}
        _ => return Err("the wheel did not reverse with the sign of the detent"),
    }
    // The TOP bound: a detent spent at row 0 moves nothing and SAYS so, rather than wrapping.
    match wheel_scroll(&mut m, list_x, list_y, 4) {
        Some(h) if !h.moved && h.scroll == 0 => {}
        _ => return Err("the wheel did not clamp at the top of the list"),
    }
    // The BOTTOM bound, from a flick far larger than the list: exactly `scroll_max`, never past it.
    match wheel_scroll(&mut m, list_x, list_y, -1000) {
        Some(h) if h.moved && h.scroll == lmax => {}
        _ => return Err("a long flick did not clamp at scroll_max"),
    }
    match wheel_scroll(&mut m, list_x, list_y, -1) {
        Some(h) if !h.moved && h.scroll == lmax => {}
        _ => return Err("the wheel did not clamp at the bottom of the list"),
    }
    // The SELECTION invariant `quarry.md` §4 states holds after a wheel exactly as it holds after a
    // keyboard move: the wheel pulled it to the viewport's edge, and `settle` left it there.
    if m.list_sel < m.list_scroll || m.list_sel >= m.list_scroll + lvis {
        return Err("a wheel left the list selection outside its viewport");
    }
    // The POINTER chooses the pane, not `m.focus` — the whole difference between a wheel and an
    // arrow key. Focus is the List here, and a detent over the TREE must still scroll the tree.
    m.focus = Pane::List;
    let list_before = m.list_scroll;
    match wheel_scroll(&mut m, tree_x, tree_y, -1000) {
        Some(h) if h.pane == "tree" && h.moved && h.scroll == tmax => {}
        _ => return Err("a detent over the tree pane did not scroll the tree"),
    }
    if m.list_scroll != list_before {
        return Err("a wheel over the tree moved the list's viewport");
    }
    if m.tree_sel < m.tree_scroll || m.tree_sel >= m.tree_scroll + tvis {
        return Err("a wheel left the tree selection outside its viewport");
    }
    // Over Quarry, over NEITHER pane (the path bar): nothing scrolls and nothing is disturbed.
    let (tb, lb) = (m.tree_scroll, m.list_scroll);
    if wheel_scroll(&mut m, small.w / 2, small.bar_h() / 2, -3).is_some() {
        return Err("the path bar claimed a wheel");
    }
    if m.tree_scroll != tb || m.list_scroll != lb {
        return Err("a wheel over the path bar moved a viewport");
    }
    // ── the click grammar is FINAL, and a scroll is not a press ──────────────────────────────────
    // A wheel writes no stamp, so it can neither complete a double-click nor break a half-made one.
    // Asserted on the stamp itself AND end to end: press a row, scroll, press it again — the launch
    // the operator asked for still arrives.
    m.list_scroll = 0;
    m.list_sel = 0;
    m.settle();
    m.click_ms = 4242;
    m.click_row = 7;
    m.click_pane = Pane::Tree;
    let _ = wheel_scroll(&mut m, list_x, list_y, -2);
    let _ = wheel_scroll(&mut m, tree_x, tree_y, 2);
    if m.click_ms != 4242 || m.click_row != 7 || m.click_pane != Pane::Tree {
        return Err("a wheel disturbed the click stamp");
    }
    m.list = alloc::vec![DirEnt {
        name: String::from("VUG.ELF"),
        kind: NodeKind::File,
        size: 12568,
        mtime: None
    }];
    m.list_scroll = 0;
    m.list_sel = 0;
    m.click_ms = 0;
    m.settle();
    if !matches!(content_press(&mut m, px_x, row0_y), Act::None) {
        return Err("the first press of the scroll-between-clicks case launched something");
    }
    // A one-row list cannot scroll, which is exactly the point: the wheel must be inert here and
    // must still not eat the stamp.
    let _ = wheel_scroll(&mut m, list_x, list_y, -1);
    match (content_press(&mut m, px_x, row0_y), clock_live) {
        (Act::Open { opener, path: p, .. }, true) if opener == "launch" && p == "/apps/VUG.ELF" => {}
        (Act::None, false) => {} // the zero-clock guard, as everywhere else in this battery
        (_, true) => return Err("a scroll between two presses broke the double-click"),
        (_, false) => return Err("a double-click fired on a zero clock"),
    }
    // ── `wheel_next` swept, rather than sampled ──────────────────────────────────────────────────
    // The two properties the clamps rest on, over a space no hand-picked case covers: the result is
    // never past either bound, and the sign of the detent is the direction of travel.
    for smax in [0usize, 1, 7, 64, 4096] {
        for scroll in [0usize, 1, smax / 2, smax] {
            for d in [-127i32, -8, -1, 1, 8, 127] {
                let n = wheel_next(scroll, smax, d);
                if n > smax {
                    return Err("wheel_next ran past scroll_max");
                }
                let from = scroll.min(smax);
                if (d > 0 && n > from) || (d < 0 && n < from) {
                    return Err("wheel_next travelled against the sign of the detent");
                }
            }
        }
    }

    Ok((small.w * small.h, bench.w * bench.h))
}

/// Run [`selftest_result`] and print the one uncounted witness line.
#[cfg(feature = "witness")]
pub fn selftest() {
    // FACETPNG — the image viewer's decoder fixture, chained here for the reason `crystal::selftest`
    // states for `winmenu` and `door_selftest`: a battery names ONE furniture fixture and the family
    // reaches the rest, so a surface added under `video/` never needs a line in a router file another
    // lane owns. It runs FIRST because it is pure — a synthetic PNG through the real zlib entry, no
    // panel, no volume, no window — so it cannot be skipped by a DECLINE in anything below it, and
    // `facet::selftest` latches `DONE` so the second chain (from `door_selftest`, which is the arm
    // the x86 battery reaches) prints nothing twice.
    #[cfg(feature = "facet")]
    crate::video::facet::selftest();
    // FILEVIEW — the text viewer's fixture (`DONE`-latched, so both chains print once).
    crate::video::fileview::selftest();
    // QUARRYSTAMP (SR3) — chained for the same reason and in the same shape, and it is the leg of
    // this family that runs identically on both arches: no panel, no window, no medium. Ahead of the
    // verdict below so a DECLINE in the geometry legs cannot take the invalidation proof with it;
    // its own `DONE` latch makes the second chain (from `door_selftest`) a no-op.
    stamp_selftest();
    // QUARRYVOL (QUARRYX86) — the live-mount-table proof, chained in the same shape and for the same
    // reason: it builds a `Model` against a synthetic geometry, so it needs no panel and no window
    // and cannot be taken down by a DECLINE below. Its own `DONE` latch makes the `door_selftest`
    // chain a no-op wherever both batteries run.
    vol_selftest();
    // QUARRYLAUNCH — the launch seam, chained from BOTH battery arms for the reason the three above
    // are: aarch64's desktop reaches THIS function and x86's reaches `door_selftest`, and x86 is the
    // arch the fixture exists for. Its own `DONE` latch makes the second chain a no-op.
    launch_selftest();
    // QUARRYOPEN — the OPEN GESTURE, chained in the same shape and for a reason flight 11 made
    // sharp: leg 11 of [`selftest_result`] is the only place the double-press was ever driven, and
    // `selftest_result` is reached ONLY from this function — which the x86 battery never calls. So
    // on the arch Peter flies, the gesture behind *"could not open a file"* had no fixture at all.
    // Chained from both arms with its own `DONE` latch, so it runs exactly once on either.
    open_selftest();
    match selftest_result() {
        Ok((a, b)) => serial_println!(
            ":: QUARRY: geometry+scroll+tree+hit+dedupe+exec+dblclick+cache+launch+wheel — 640x480 surf_px={} 1920x1200 surf_px={} dbl={}ms cache={} wheel={}rows :: PASS ::",
            a, b, DOUBLE_CLICK_MS, MAX_CACHE, WHEEL_ROWS
        ),
        Err(why) => serial_println!(":: QUARRY: {} :: FAIL ::", why),
    }
}

/// QUARRYDOOR (KEYDOORS F1, then SO9/R24) — **an arrow reaches a FOCUSED Quarry through the SHELL
/// DOOR, and `<Enter>`/`<Backspace>` reach the SHELL past an unfocused one.**
///
/// F1's original claim was reachability: `key_route` had one caller and it was the EL0 ring door.
/// SO9 added the second half — reachability without a focus gate is key THEFT — and R24 deleted the
/// escape hatch that made the theft survivable. Legs 3 and 4 below are those two, and they are the
/// legs that GO RED on the pre-SO9 tree: leg 3 saw `Event::Unknown` for `<Enter>` (Quarry ate it) and
/// leg 4 saw the window gone (Esc closed it).
///
/// ### Which seam this drives, and why it is a different claim from [`selftest`]
///
/// [`selftest`] is pure logic and [`key_route`] has always been correct; the KEYDOARS F1 defect was
/// never in the callee. It was that `key_route` had exactly ONE caller in the whole tree —
/// `arch/aarch64/syscall.rs:13211`, the EL0 RING door — so on every SHELL path the function was
/// unreachable. A fixture that calls `key_route` directly would have passed on the broken tree, which
/// makes it worthless as a proof of this fix.
///
/// So this one drives **`arch::x86_64::syscall::wc_route_event`** — x86's actual shell door, the
/// function `main.rs`'s two x86 drains call for every event, and the exact statement F1 edited. That
/// is the same choice `wmdirect_selftest` made for the pointer chain and for the same reason: assert
/// against the REAL chain, never against a transcription of it.
///
/// ### Why x86 only, stated rather than silently skipped
///
/// The other two doors F1 fixed are `main.rs` drain loops (`jd2_console_pump`,
/// `pump_usb_into_gui`) — they are not functions a fixture can call, they only exist inside a running
/// pump, and the aarch64 QEMU targets emulate no HID to feed one. Those two folds are scoreable only
/// from a metal capture, and SO9 gave that capture a better witness than the close line it used to
/// name: every key `key_route` is asked about while the window is live now prints
/// `[quarry] key_route key=<class> focus=<0|1> took=<0|1>` ([`key_witness`]), so a bench seat scores the
/// aarch64 doors by pairing each `KEY 0x..` echo with its route line — `focus=0 took=0` beside a
/// shell keystroke is SO9 fixed, and any `took=1` with `focus=0` is SO9 back. This leg says so on the
/// wire rather than reporting a silent PASS that covered one arch.
///
/// ### Legs
///
/// 1. `open` — Quarry is on the glass (`on_glass()`, i.e. a live row ABOVE `wm::shell_z()`) AND
///    holds focus, because [`open`] raises through `wm::focus_changed(OWNER)`.
///    A DECLINE is a SKIP, not a FAIL: at 640x480 `open()` refuses by design so the pixel-exact video
///    battery is unperturbed, and that refusal is not this fixture's defect.
/// 2. `arrow` — `wc_route_event(Key(KEY_DOWN))` is CONSUMED (`Event::Unknown`) while Quarry is FOCUSED.
///    Down-arrow, the key that fell through to `handle_key` on every board before F1.
/// 3. `enter_blind` — **SO9, and the leg this fixture exists for now.** Focus is handed to the
///    console owner (`wm::focus_changed(KERNEL_OWNER_CONSOLE)`, which raises the console's rows and
///    leaves `SHELL_Z` alone, so Quarry is STILL ON THE GLASS — asserted, not assumed), and then
///    `wc_route_event(Key(b'\r'))` must come back UNCHANGED. That is a shell `<Enter>` reaching the
///    drain past an open file manager: the exact gesture that opened a FILE for the whole of the
///    Orin's render8 flight. Backspace (`0x08`) is asserted in the same breath, because the two
///    together are what a line editor cannot work without.
/// 4. `esc_keeps` — **R24.** With focus handed back to Quarry, `wc_route_event(Key(0x1B))` must come
///    back UNCHANGED and the window must still be there. Esc dismisses menus only; the `close()` arm
///    that used to sit in `key_route` is retracted by ruling, and this leg is the tripwire against a
///    reader restoring it (`docs/dev/RULINGS.md` R24).
/// 5. `shut` — THE CONTROL, and the leg that makes leg 2 mean something. With Quarry closed,
///    `key_route(Key(KEY_DOWN))` must return FALSE: `on_glass()` is the conjunct that stops a closed file
///    manager stealing the shell's arrows, and a fixture that only ever tested the open case could not
///    tell a working guard from a missing one.
///
/// Focus is snapshotted at entry and restored at exit, the discipline `winmenu::selftest` and
/// `dock`'s fixture already keep: a witness that leaves `FOCUS_ASID` naming a row it invented is a
/// witness that changes the boot it was measuring.
#[cfg(feature = "witness")]
pub fn door_selftest() {
    use core::sync::atomic::AtomicBool;
    // FACETPNG, the SECOND chain — and it is not redundant with the one in [`selftest`]. The two
    // batteries reach DIFFERENT functions: aarch64's desktop calls `quarry::selftest` from
    // `desktop_firmware::activate`, while x86's calls `crystal::selftest`, whose tail calls THIS
    // function and never that one. Chaining both is what makes the decoder fixture run on both
    // arches without a line in `arch/x86_64/syscall.rs`; `facet::selftest`'s own `DONE` latch makes
    // the second call a no-op wherever both paths run. Ahead of this function's own `DONE` swap, so
    // it is not lost to a battery that already ran the door legs.
    #[cfg(feature = "facet")]
    crate::video::facet::selftest();
    // FILEVIEW — the text viewer's fixture (`DONE`-latched, so both chains print once).
    crate::video::fileview::selftest();
    // QUARRYSTAMP (SR3) — the invalidation-stamp proof, chained here for the reason the FACETPNG
    // block above states: this is the arm the x86 battery reaches (`crystal::selftest`'s tail), and
    // `selftest` — the arm aarch64's desktop reaches — is the other one. Ahead of this function's own
    // `DONE` swap, so a battery that already ran the door legs does not lose it.
    stamp_selftest();
    // QUARRYVOL (QUARRYX86) — and THIS is the chain that matters for it: x86 is the arch whose
    // `mount_prefixes` was `Vec::new()`, and `crystal::selftest`'s tail is the only battery arm that
    // reaches this file there. Ahead of the `DONE` swap below for the same reason as the two above.
    vol_selftest();
    // QUARRYLAUNCH — and THIS is the chain that matters for it too, for the identical reason: x86 is
    // the arch whose `launch` was the `no-vfs-on-this-arch` shim, and `crystal::selftest`'s tail is
    // the only battery arm that reaches this file there. Ahead of the `DONE` swap below with the
    // three above, so a battery that already ran the door legs does not lose the launch witness.
    launch_selftest();
    // QUARRYOPEN — and THIS is the chain that matters MOST for it: x86 is the arch flight 11 flew,
    // and this tail is the only battery arm that reaches this file there. The open gesture's only
    // previous fixture (leg 11 of `selftest_result`) hangs off `selftest`, which x86 never calls.
    // Ahead of the `DONE` swap below with the four above, so a battery that already ran the door
    // legs does not lose the open witness.
    open_selftest();
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
    {
        serial_println!(
            ":: QUARRYDOOR: this arch's shell doors are main.rs drain loops (jd2_console_pump, pump_usb_into_gui) — not callable from a fixture, and no HID is emulated to drive one; score them from a metal capture by pairing each `KEY 0x..` echo with its `[quarry] key_route key= focus= took=` line (SO9: focus=0 took=0 is a key on its way to the shell; focus=0 took=1 anywhere is SO9 back) :: SKIP ::"
        );
    }
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    {
        // Snapshot BEFORE the first `open()`, which raises through `focus_changed(OWNER)`.
        let saved_focus = wm::focus_asid();
        if is_open() {
            close();
        }
        open();
        if !is_open() {
            wm::focus_changed(saved_focus);
            serial_println!(
                ":: QUARRYDOOR: quarry declined to open — see the `[quarry] DECLINE reason=` line above (640x480 refuses by design) :: SKIP ::"
            );
            return;
        }
        let win = WIN.load(Ordering::Relaxed);
        let leg_open = on_glass() && wm::focus_asid() == OWNER;
        // Leg 2 — an ARROW, through the door, while Quarry is FOCUSED.
        let arrow = crate::arch::x86_64::syscall::wc_route_event(crate::pal::Event::Key(una_abi::KEY_DOWN));
        let leg_arrow = leg_open && matches!(arrow, crate::pal::Event::Unknown);
        // Leg 3 (SO9) — focus to the CONSOLE, Quarry still on the glass, and the shell's two
        // indispensable keys must come back UNCHANGED. `KERNEL_OWNER_CONSOLE` and not the shell slot
        // `0`: the `asid == 0` arm of `focus_changed` gives `SHELL_Z` a fresh z, which would park
        // Quarry and let `on_glass()` pass this leg for the wrong reason. `still_glass` is asserted
        // so the leg can only be green because FOCUS declined the key.
        wm::focus_changed(wm::KERNEL_OWNER_CONSOLE);
        let still_glass = on_glass();
        let enter = crate::arch::x86_64::syscall::wc_route_event(crate::pal::Event::Key(b'\r'));
        let bsp = crate::arch::x86_64::syscall::wc_route_event(crate::pal::Event::Key(0x08));
        let leg_blind = still_glass
            && !matches!(enter, crate::pal::Event::Unknown)
            && !matches!(bsp, crate::pal::Event::Unknown)
            && is_open();
        // Leg 4 (R24) — focus back to Quarry, and <Esc> must NOT close it.
        wm::focus_changed(OWNER);
        let esc = crate::arch::x86_64::syscall::wc_route_event(crate::pal::Event::Key(0x1B));
        let leg_esc_keeps = !matches!(esc, crate::pal::Event::Unknown)
            && is_open()
            && wm::info(win).is_some();
        // Leg 5 — the control: a CLOSED Quarry consumes nothing.
        close();
        let leg_shut = !key_route(crate::pal::Event::Key(una_abi::KEY_DOWN));
        // Restore: if a red leg left the row standing, take it back rather than leaving a file
        // manager on the operator's desktop — and give the focus owner back whatever held it.
        if wm::info(win).is_some() {
            close();
        }
        wm::focus_changed(saved_focus);
        let ok = leg_open && leg_arrow && leg_blind && leg_esc_keeps && leg_shut;
        serial_println!(
            ":: QUARRYDOOR: win={} seam=arch::x86_64::syscall::wc_route_event focused_on_glass={} arrow_consumed={} unfocused_enter_bsp_pass={} esc_keeps_window={} closed_consumes_nothing={} :: {} ::",
            win, leg_open, leg_arrow, leg_blind, leg_esc_keeps, leg_shut,
            if ok { "PASS" } else { "FAIL" }
        );
    }
}

// ── QUARRYSTAMP (LEDGER SR3) — the cache-invalidation stamp advances for NAMESPACE mutations ──────

/// SR3's fixture: **[`volume_gen`] — the one number [`Model::collect_cached`] compares — advances
/// once per successful listing-changing mutation the VFS performs, and NOT for a listing, NOT for a
/// refusal.**
///
/// # What it drives, and why that is the shell's path
///
/// Every leg calls a `MountTable` method: `create`, `write`, `unlink`, `remove_dir`. Those are not
/// near the shell verbs' path, they ARE it — `shell::fs_mkdir` is `mt.create(&path, NodeKind::Dir,
/// SHELL_PRINCIPAL)`, `fs_rmdir` is `mt.remove_dir(&path, SHELL_PRINCIPAL)`, and `SHELL_PRINCIPAL`
/// is `KERNEL_PRINCIPAL`; the verbs' own bodies add only the console line and the errno spelling.
/// The bump sits in `MountTable`, ABOVE the backend dispatch, so the volume underneath is not part
/// of the claim — which is why the mutating legs run on `vfs::nsgen_mock_table()`'s in-RAM volume
/// (that function's header carries the full argument, including the `fs/fat.rs` X86 FAT-MUTATOR
/// ROSTER row a live-FAT fixture would have owed).
///
/// # The legs, and which of them can fail for the right reason
///
/// 1. **control, LISTING** — `read_dir("/")` on the mock, then on the LIVE table
///    (`shell::vfs_mount_table()`, the same call `reload_roots` makes): the stamp must not move. A
///    counter bumped by reads would clear the cache on the very operation the cache exists for.
/// 2. **mkdir** — `create(kind=Dir)`: +1. This is the RMDIR-era mutation SR3's row names first.
/// 3. **create + write** — a file and a size-changing write: +1 each (`DirEnt::size` is listed).
/// 4. **control, REFUSAL** — the same `mkdir` again (`Backend("exists")`) and a `mkdir` as a
///    principal the volume denies: the stamp must not move for either. This is the leg that makes
///    `ns_bump`'s `is_ok()` a claim rather than an implementation detail.
/// 5. **rm + rmdir** — `unlink` then `remove_dir`: +1 each, and the volume is left as it was found.
///
/// **Go-red:** delete the `ns_bump` wrapper at ONE seam in `fs/vfs.rs` (e.g. `MountTable::create`)
/// and the two `create` legs stop stepping — `mutations=3` instead of 5, `-> FAIL`.
///
/// Uncounted single line, the `[quarry]` family's idiom, and it touches no window, no focus and no
/// medium — so it may run on either battery's chain without disturbing the fixture beside it.
#[cfg(feature = "witness")]
pub fn stamp_selftest() {
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL};
    use core::sync::atomic::AtomicBool;
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    const D: &str = "/QSTAMP";
    const F: &str = "/QSTAMP/Q.TXT";
    let mt = crate::fs::vfs::nsgen_mock_table();
    let before = volume_gen();
    let mut at = before;
    // 1a. A LISTING moves nothing.
    let _ = mt.read_dir("/");
    let quiet_list = volume_gen() == at;
    // 1b. …and neither does a listing of the LIVE namespace, through the call `reload_roots` makes.
    let live = crate::shell::vfs_mount_table();
    let live_mounts = live.prefixes().len();
    let _ = live.read_dir("/");
    let quiet_live = volume_gen() == at;
    // 2. mkdir.
    let made = mt.create(D, NodeKind::Dir, KERNEL_PRINCIPAL).is_ok();
    let step_mkdir = volume_gen() == at + 1;
    at = volume_gen();
    // 3. create + a size-changing write.
    let touched = mt.create(F, NodeKind::File, KERNEL_PRINCIPAL).is_ok();
    let step_create = volume_gen() == at + 1;
    at = volume_gen();
    let wrote = mt.write(F, 0, b"quarry stamp", KERNEL_PRINCIPAL).is_ok();
    let step_write = volume_gen() == at + 1;
    at = volume_gen();
    // 4. The two refusals — an existing name, and a principal the volume denies.
    let eexist = mt.create(D, NodeKind::Dir, KERNEL_PRINCIPAL).is_err();
    let denied = mt.create("/QSTAMP2", NodeKind::Dir, "nobody").is_err();
    let quiet_refusal = volume_gen() == at;
    // 5. rm + rmdir, and the self-clean.
    let removed = mt.unlink(F, KERNEL_PRINCIPAL).is_ok();
    let step_unlink = volume_gen() == at + 1;
    at = volume_gen();
    let rmdired = mt.remove_dir(D, KERNEL_PRINCIPAL).is_ok();
    let step_rmdir = volume_gen() == at + 1;
    let clean = matches!(mt.read_dir("/"), Ok(rows) if rows.is_empty());
    let after = volume_gen();
    let mutations = after.wrapping_sub(before);
    let ok = quiet_list
        && quiet_live
        && made
        && step_mkdir
        && touched
        && step_create
        && wrote
        && step_write
        && eexist
        && denied
        && quiet_refusal
        && removed
        && step_unlink
        && rmdired
        && step_rmdir
        && clean
        && mutations == 5; // create(dir) + create(file) + write + unlink + remove_dir — the five SUCCEEDED mutations; the two refusals and the two listings are the zeroes.
    serial_println!(
        ":: QUARRYSTAMP: before={} after={} mutations={} seam=fs::vfs::MountTable live_mounts={} \
         quiet_list={} quiet_live={} mkdir={}/{} create={}/{} write={}/{} eexist={} denied={} \
         quiet_refusal={} rm={}/{} rmdir={}/{} clean={} -> {} ::",
        before, after, mutations, live_mounts,
        quiet_list, quiet_live, made, step_mkdir, touched, step_create, wrote, step_write,
        eexist, denied, quiet_refusal, removed, step_unlink, rmdired, step_rmdir, clean,
        if ok { "PASS" } else { "FAIL" }
    );
}

// ── QUARRYVOL (QUARRYX86) — the tree is built from the LIVE mount table, on every arch ────────────

/// QUARRYX86's fixture: **[`mount_prefixes`] returns the mount table's own prefixes, and the tree
/// [`Model::new`] builds from them has at least one row per mount — on the arch where both of those
/// used to be zero.**
///
/// # What it measures
///
/// Three numbers off ONE freshly built [`Model`], the same object [`open`] builds and the same
/// construction path (`reload_roots` → `expand(0)` → `landing` → `show`), just without a window:
///
///  * `table` — `shell::vfs_mount_table().prefixes().len()`, read DIRECTLY from the table rather
///    than through [`mount_prefixes`]. That is what makes the go-red work: the two sides of the
///    comparison do not share the code under test.
///  * `mounts` — `Model::mounts.len()`, i.e. what [`mount_prefixes`] actually handed the model.
///  * `rows` — `Model::tree.len()`, the number the `[quarry] open volumes … tree-rows=` line prints.
///
/// and the verdict is three claims: the two PREFIX LISTS are equal element-for-element (not merely
/// the same length — a table with three volumes and a shim that invented three others would pass a
/// count test), `mounts` is non-empty, and EVERY MOUNT IS REACHABLE in the tree (`reach=<k>/<mounts>`,
/// QUARRYVOL2). That is the FILE MANAGER half: prefixes in a `Vec` prove nothing if `collect` still refuses,
/// because [`Model::expand`] turns a collector error into an empty child list and leaves the tree at its
/// single root row. A mount is reached when it is a root row itself, or its first path component is a child
/// of the root (`/apps`, `/lib`, and `/volumes/UnaOS` + `/volumes/boot` through `volumes`).
///
/// # Why reachability and not `rows >= mounts` (QUARRYVOL2, PISPEC pi-ledger PI21)
///
/// The count rule held while every mount sat one level below `/`. ROOTDISK (B390) nests `/volumes/UnaOS` and
/// VOLUMES (B366 M2, `fs::volumes::view`) withdraws `boot` from `/` once the partition is shown under Volumes,
/// so the Pi's six mounts render 1 + {apps, lib, volumes} = 4 rows with every one of them reachable (`rows=4`,
/// PIKERNEL8TEST2 serial-pi.log:851). The withdrawn `boot` counts as reached through `volumes`; any other
/// unshown component is a real miss. `==` on rows would still encode one machine's volume list into a
/// fixture that must also run on a Pi with a stick in it; reachability does not.
///
/// # SKIP, and when it is honest
///
/// A board whose `vfs_mount_table()` binds nothing (BOOTROOT found no disk; QEMU raspi4b with no
/// medium) reports `table=0` and SKIPs. That is not the defect this fixture hunts — an empty table
/// legitimately produces an empty tree, and scoring it FAIL would make the witness a disk detector.
/// The defect is a NON-EMPTY table beside an empty model, which is exactly the pair VIDSMALL's SR3
/// capture printed on the rMBP (`live_mounts=3` next to `mounts=[] roots=[] tree-rows=0`).
///
/// **Go-red:** point [`mount_prefixes`] at an empty list (`fn mount_prefixes() -> Vec<String> {
/// Vec::new() }` — literally the x86 twin QUARRYX86 deleted) and this reds with `mounts=0 table=3
/// rows=1 … match=false -> FAIL`, because `table` is read past the shim.
///
/// Uncounted single line, the `[quarry]` family's idiom. It opens no window, takes no focus and
/// mutates nothing — the geometry is a synthetic 1920x1200 panel handed to [`geometry`], not the
/// live one — so it may run on either battery's chain beside [`stamp_selftest`].
#[cfg(feature = "witness")]
pub fn vol_selftest() {
    use core::sync::atomic::AtomicBool;
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    // The table, read WITHOUT `mount_prefixes` — the independent side of the comparison.
    let table: Vec<String> = {
        let mt = crate::shell::vfs_mount_table();
        let mut v: Vec<String> = mt.prefixes().iter().map(|p| String::from(*p)).collect();
        v.sort();
        v
    };
    let Some(g) = geometry(1920, 1200) else {
        serial_println!(
            ":: QUARRYVOL: geometry(1920x1200) declined — no panel geometry to build a Model against :: SKIP ::"
        );
        return;
    };
    let m = Model::new(g);
    let mounts = m.mounts.len();
    let rows = m.tree.len();
    let same_list = m.mounts == table;
    if table.is_empty() {
        serial_println!(
            ":: QUARRYVOL: mounts={} table=0 rows={} match={} — this board's `shell::vfs_mount_table()` binds no volume, so an empty tree is the honest answer and there is nothing to compare :: SKIP ::",
            mounts, rows, same_list
        );
        return;
    }
    let boot_withdrawn = crate::fs::volumes::boot_alias_bound(); let child = |c: &str| m.tree.iter().any(|r| r.depth == 1 && r.name == c); let reach = m.mounts.iter().filter(|p| m.tree.iter().any(|r| r.depth == 0 && r.path == **p) || { let c = p.trim_start_matches('/').split('/').next().unwrap_or(""); child(c) || (boot_withdrawn && c == "boot" && child("volumes")) }).count(); let ok = same_list && mounts > 0 && reach == mounts; // QUARRYVOL2 (PISPEC, PI21): every mount REACHABLE (a root row, or its first component a child of the root; `boot` withdrawn by VOLUMES is reached through `volumes`), not `rows >= mounts` — line-NEUTRAL
    serial_println!(
        ":: QUARRYVOL: mounts={} table={} rows={} seam=fs::vfs::MountTable::prefixes \
         model={:?} live={:?} roots={} same_list={} nonempty={} reach={}/{} cwd={} err={:?} \
         match={} -> {} ::",
        mounts, table.len(), rows,
        m.mounts, table,
        m.tree.iter().filter(|r| r.depth == 0).count(),
        same_list, mounts > 0, reach, mounts, m.cwd, m.err,
        ok,
        if ok { "PASS" } else { "FAIL" }
    );
}

/// QUARRYLAUNCH — the double-click LAUNCH seam, driven on the arch that until this arc could not take
/// it. Appended at the FILE TAIL so nothing below it can move a `panic::Location` (LAWS §5).
///
/// ### What it claims, and what it deliberately does not
///
/// The claim is [`launch`]: that Quarry resolves an absolute path through `shell::vfs_mount_table`,
/// reads the image, and reaches `arch::syscall::spawn_user_image_bg` WITH A PID COMING BACK — on both
/// arches, out of one body. That is exactly the sentence the deleted x86 shim made false, so it is the
/// sentence the fixture has to make falsifiable. The `cfg`-free half above it — the double-click
/// predicate, the gesture, and [`run_act`]'s reap-then-ceiling pre-check — is arch-neutral code that
/// the door and press fixtures already drive, so re-driving it here would widen the fixture without
/// widening the claim. [`launch`] is called directly for the same reason `vol_selftest` reads
/// `vfs_mount_table().prefixes()` rather than going through `mount_prefixes`: the thing under test
/// should not also be the thing doing the measuring.
///
/// ### Why it is safe to run inside a battery
///
/// It leaves the boot as it found it. The job it starts is killed through `arch::syscall::bg_kill`
/// before the function returns and the table is reaped, so no row, window or ASID survives into the
/// fixtures that run after — the discipline `winmenu::selftest`, `dock`'s fixture and `door_selftest`
/// all keep about focus. On x86 it runs on the `winx_launcher` task, which is the task WINX-1 already
/// spawns ring-3 windows from, so nothing new about ring-3 dispatch is being assumed here.
///
/// ### SKIP, and when it is honest
///
/// A board with no program source mounted has no ELF to launch, and scoring that FAIL would make this
/// a storage detector rather than a launch witness — the same line `vol_selftest` draws. It SKIPs,
/// naming every candidate it asked for, so an empty verdict is never silent.
///
/// **Go-red:** restore the deleted x86 arm (`#[cfg(not(target_arch = "aarch64"))] fn launch(_: &str)
/// -> String { … "no-vfs-on-this-arch" … }`) and this reds on x86 with
/// `jobs=0->0 line="no VFS mount table on this arch yet (vfs.md 12.4)" started=false -> FAIL`, because
/// the returned line and the job table are read past the seam, not from it.
#[cfg(all(
    feature = "witness",
    any(
        target_arch = "x86_64",
        all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0"))
    )
))]
pub fn launch_selftest() {
    use core::sync::atomic::AtomicBool;
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    // The candidates are the EL0 programs both arches stage into the program source, most-inert
    // first: VUG is a small window that idles, STAT is the desktop's own second window, PULSE spins.
    const CANDIDATES: [&str; 3] = ["/apps/VUG.ELF", "/apps/STAT.ELF", "/apps/PULSE.ELF"];
    let mut pick: Option<(&str, u64)> = None;
    {
        let mt = crate::shell::vfs_mount_table();
        for p in CANDIDATES {
            if let Ok(s) = mt.stat(p) {
                if !matches!(s.kind, crate::fs::vfs::NodeKind::Dir) && s.size > 0 {
                    pick = Some((p, s.size));
                    break;
                }
            }
        }
    }
    let Some((path, size)) = pick else {
        serial_println!(
            ":: QUARRYLAUNCH: candidates={:?} — none of them stats as a non-empty file, so this board has no program source mounted to launch from and there is nothing to test :: SKIP ::",
            CANDIDATES
        );
        return;
    };
    let before = JOBS.lock().len();
    let line = launch(path, None);
    let after = JOBS.lock().len();
    let started = line.starts_with("started pid");
    let row = JOBS.lock().last().map(|j| (j.pid, j.asid));
    let ok = started && after == before + 1 && row.is_some();
    serial_println!(
        ":: QUARRYLAUNCH: path={} bytes={} seam=quarry::live::launch->arch::syscall::spawn_user_image_bg \
         jobs={}->{} row={:?} line={:?} started={} row_added={} match={} -> {} ::",
        path, size, before, after, row, line, started, after == before + 1,
        ok,
        if ok { "LAUNCHED" } else { "FAIL" }
    );
    // Leave the boot as found: kill what this fixture started, then reap the row it left.
    if let Some((pid, asid)) = row {
        if ok {
            let verdict = crate::arch::syscall::bg_kill(pid, asid);
            serial_println!(
                ":: QUARRYLAUNCH: cleanup pid={} asid={} -> {} (the fixture never leaves a job, a window or an ASID behind) ::",
                pid, asid, verdict
            );
        }
    }
    reap_jobs();
}

/// The ringless counterpart of [`launch_selftest`] — an aarch64 desktop build with no EL0 layer, so
/// there is no `arch::syscall` to spawn through and the seam under test is the refusal, not a launch.
///
/// It exists so the two battery chains can call the fixture unconditionally instead of repeating the
/// EL0 predicate at each call site — the same reason [`reap_jobs`] keeps a ringless twin, and stated
/// there at length.
#[cfg(all(
    feature = "witness",
    not(any(
        target_arch = "x86_64",
        all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0"))
    ))
))]
pub fn launch_selftest() {
    serial_println!(
        ":: QUARRYLAUNCH: this build has no EL0 layer (none of `baremetal` / `tegra_el0` / `virt_el0`), so `arch::syscall::spawn_user_image_bg` is not compiled and the launch seam's only honest answer here is the `REFUSED reason=no-el0-layer` arm :: SKIP ::"
    );
}

// ── QUARRYOPEN (rMBP flight 11) — a FILE ROW OPENS, and the wire says by what ────────────────────

/// **QUARRYOPEN's fixture: the gesture, the words, and the window — through the seam the click
/// router calls.**
///
/// # The flight this exists for
///
/// Peter, flight 11 (2026-09-22): *"quarry rows open fine, but could not open a file"*. The capture
/// (`~/unaos-bench/scratch/rmbp-0915/quarryopen-logs/f11.log`, `awk index()`) says why, and it is
/// three separate facts that the old wire could not tell apart:
///
///   1. **There was no double-press on that wire at all.** The two presses on the file row are
///      `[ 844506ms] press at (399,427) row=15 kind=file -> select` and
///      `[ 851023ms] press at (389,425) row=15 kind=file -> select` — 6517 ms apart, with
///      `[ 846253ms] press at (18,527) row=1 kind=dir -> select` BETWEEN them. `is_double` tests the
///      pane as well as the row, so that tree press re-stamped `click_pane = Pane::Tree` and broke
///      the pair on a second, independent ground. No window width would have opened that file.
///   2. **The wire never said the row was openable.** `kind=file -> select` is the same line for
///      `VUG.ELF`, for a screenshot and for `CONFIG.TXT`, so an operator could not learn from the
///      capture that the gesture existed, let alone that it was theirs to make. That is what
///      [`press_witness`]'s new `-> open kind=… handler=…` tail repairs.
///   3. **The clock the window is measured on is the DRAIN's**, and flight 11 measured its jitter:
///      264 / 200 / 300 ms from each `:: PTR: … (down edge)` to the `[quarry] press` it produced,
///      against `[ptrinstall] lag_max_ms=678`. [`DOUBLE_CLICK_MS`]'s doc carries the arithmetic; the
///      window is 500 ms because of it.
///
/// # What it drives, and why through this seam
///
/// [`press_and_witness`] — the function [`press_route`] itself calls, one lock deeper. So the
/// `[quarry] press at …` lines this fixture puts on the wire are REAL lines from the real path, and
/// a capture of the battery run can be read with exactly the `awk index($0,"[quarry]")` a flight
/// capture is read with. Everything above that seam is `wm::hit_test`, the panel→source arithmetic
/// and the window table, which a fixture cannot build without perturbing the very rows the rest of
/// this battery asserts pixels of — leg 11 of [`selftest_result`] draws the same line for the same
/// reason.
///
/// Disk-free: the list is hand-built, so the leg is honest on a board with no volume mounted. It
/// stops at the `Act` and never calls [`run_act`], so nothing is spawned and no window is minted;
/// the HANDLER's own witness is `QUARRYLAUNCH`'s (`[quarry] launch …` / `:: QUARRY-LAUNCH: …`),
/// which runs in this same battery and is where a reader pairs the decision with its effect.
///
/// # The legs
///
///   * **1 — agreement.** [`open_handler`]'s token and [`Model::activate_row`]'s `Act` must name the
///     same opener for every name, including under `cfg(facet)`. A witness that promised an opener
///     the image cannot reach would be worse than the silence it replaced.
///   * **2 — the window.** A real double-press is ~180 ms of hand; flight 11 measured ~100 ms of
///     drain spread on top. Both are pinned INSIDE the window, the boundary is pinned exactly, and
///     one millisecond past it is pinned outside.
///   * **3 — the gesture and its words**, end to end: a dir press selects, a file double-press opens
///     and says by what, and an unopenable file's double-press says `select` and why.
///   * **4 — pointer/keyboard parity.** Enter's tail and the press's tail are the same string,
///     because they are the same [`act_tail`] over the same `Act`.
///
/// **Go-red:** set [`DOUBLE_CLICK_MS`] to `0`. Leg 2's 180 ms pin fails immediately
/// (`window=[180ms=no …]`) and leg 3's `elf=` reads `select` instead of
/// `open kind=elf handler=launch`, so this prints `:: QUARRYOPEN: … :: FAIL ::` — the two halves of
/// the claim failing independently, which is what stops a green board from confusing a working
/// gesture with an absent one.
#[cfg(feature = "witness")]
pub fn open_selftest() {
    use core::sync::atomic::AtomicBool;
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let Some(small) = geometry(640, 480) else {
        serial_println!(
            ":: QUARRYOPEN: geometry(640x480) declined — no panel geometry to build a Model against :: SKIP ::"
        );
        return;
    };

    // ── leg 1: the token and the Act name the same opener ────────────────────────────────────────
    // `activate_row` needs a model; it gets a throwaway one whose list is exactly the names under
    // test. Directories are deliberately absent from this leg: their arm calls `navigate`, which
    // reaches the VFS, and this fixture owes no board a volume.
    let mut m = Model {
        geom: small,
        hover: Hover::None,
        tree: Vec::new(),
        tree_sel: 0,
        tree_scroll: 0,
        cwd: String::from("/apps"),
        list: Vec::new(),
        list_truncated: false,
        list_sel: 0,
        list_scroll: 0,
        focus: Pane::List,
        err: None,
        mounts: Vec::new(),
        cache: Vec::new(),
        cache_gen: 0,
        reads: 0,
        hits: 0,
        read_cycles: 0,
        click_ms: 0,
        click_row: 0,
        click_pane: Pane::List,
        status: None,
    };
    let png_tail = if cfg!(feature = "facet") {
        "open kind=png handler=facet"
    } else {
        "select (no opener for image/png in this build)"
    };
    let png_handler = if cfg!(feature = "facet") { "facet" } else { "none" };
    let cases: [(&str, &str, &str, &str); 6] = [
        ("VUG.ELF", "elf", "launch", "open kind=elf handler=launch"),
        ("S8W.BIN", "bin", "launch", "open kind=bin handler=launch"),
        ("SCREEN6.PNG", "png", png_handler, png_tail),
        ("CONFIG.TXT", "text", "fileview", "open kind=text handler=fileview"),
        // FILETYPE (B307): a dotless name is NOT text by fiat any more — the sniff decides, and a
        // name with neither content nor a known extension is `application/octet-stream`.
        ("READ_ME", "unknown", "none", "select (no opener for application/octet-stream)"),
        ("CONFIG.CAB", "unknown", "none", "select (no opener for application/octet-stream)"),
    ];
    let mut leg_agree = true;
    for (name, kind, handler, tail) in cases {
        m.list = alloc::vec![DirEnt {
            name: String::from(name),
            kind: NodeKind::File,
            size: 64,
            mtime: None
        }];
        m.list_sel = 0;
        let act = m.activate_row(0);
        let got = act_tail(&act).unwrap_or_else(|| String::from("<not an activation>"));
        let full = join(&m.cwd, name);
        if open_kind(&full) != kind || open_handler_path(&full) != handler || got != tail {
            serial_println!(
                "[quarry] QUARRYOPEN leg1 MISMATCH name={} kind={}(want {}) handler={}(want {}) tail=\"{}\"(want \"{}\")",
                name, open_kind(&full), kind, open_handler_path(&full), handler, got, tail
            );
            leg_agree = false;
        }
    }

    // ── leg 2: the window, against the two intervals flight 11 measured ──────────────────────────
    // 180 ms is the gesture; +100 ms is the drain spread the flight's three press pairs carried
    // (264/200/300 ms from down edge to drain); 420 ms is the pair the OLD 400 ms window dropped.
    let w_gesture = is_double(1000, 1180, 3, 3, true);
    let w_jitter = is_double(1000, 1280, 3, 3, true);
    let w_slow = is_double(1000, 1420, 3, 3, true);
    let w_edge = is_double(1000, 1000 + DOUBLE_CLICK_MS, 3, 3, true);
    let w_past = is_double(1000, 1001 + DOUBLE_CLICK_MS, 3, 3, true);
    let leg_window = w_gesture && w_jitter && w_slow && w_edge && !w_past && DOUBLE_CLICK_MS >= 280;

    // ── leg 3: the gesture, through the seam the click router calls ──────────────────────────────
    // Row 0 is a DIRECTORY, so the first press is the flight's own opening move (a dir row, one
    // press, a selection) and the rows under test are never the first thing pressed.
    m.cwd = String::from("/apps");
    m.list = alloc::vec![
        DirEnt { name: String::from("SUB"), kind: NodeKind::Dir, size: 0, mtime: None },
        DirEnt { name: String::from("VUG.ELF"), kind: NodeKind::File, size: 12568, mtime: None },
        DirEnt { name: String::from("SCREEN6.PNG"), kind: NodeKind::File, size: 40960, mtime: None },
        DirEnt { name: String::from("CONFIG.TXT"), kind: NodeKind::File, size: 842, mtime: None },
    ];
    m.list_sel = 0;
    m.list_scroll = 0;
    m.click_ms = 0;
    m.focus = Pane::Tree;
    let lin = small.list_pane().inner();
    let px_x = lin.x + PAD() + 1;
    let row_y = |r: usize| lin.y + small.row_h() * (r + 1) + 1;
    // A board whose `CNTFRQ_EL0` reads 0 answers `ms() == 0` forever, and `is_double`'s guard must
    // SUPPRESS the gesture there rather than fire it on the first press. Both worlds are scored.
    let clock_live = crate::arch::ms() != 0;
    let (a_dir, out_dir) = press_and_witness(&mut m, px_x, row_y(0));
    let leg_dir = matches!(a_dir, Act::None) && out_dir == "select" && m.list_sel == 0;
    let pair = |m: &mut Model, r: usize| {
        m.click_ms = 0;
        let _ = press_and_witness(m, px_x, row_y(r));
        press_and_witness(m, px_x, row_y(r)).1
    };
    let out_elf = pair(&mut m, 1);
    let out_png = pair(&mut m, 2);
    let out_txt = pair(&mut m, 3);
    let leg_gesture = if clock_live {
        out_elf == "open kind=elf handler=launch"
            && out_png == png_tail
            && out_txt == "open kind=text handler=fileview"
    } else {
        // The zero-clock guard doing exactly its job: no activation, so no tail — the model-diff
        // word for a re-press of an already-selected row.
        out_elf == "miss" && out_png == "miss" && out_txt == "miss"
    };

    // ── leg 4: the keyboard says what the pointer says ───────────────────────────────────────────
    // Same `Act`, same `act_tail`, therefore the same sentence — the property that keeps an Enter
    // and a double-press from describing one decision two ways on one capture.
    let enter_tail = act_tail(&Act::Open { opener: String::from("launch"), path: String::from("/apps/VUG.ELF"), mime: String::from(crate::fs::filetype::UNAOS_ELF) })
        .unwrap_or_else(|| String::from("<none>"));
    let leg_parity = enter_tail == "open kind=elf handler=launch";

    let ok = leg_agree && leg_window && leg_dir && leg_gesture && leg_parity;
    serial_println!(
        ":: QUARRYOPEN: dbl={}ms clock={} stamp=drain(arch::ms in content_press) agree={} \
window=[180ms={} 280ms={} 420ms={} {}ms={} {}ms={}] dir=\"{}\" elf=\"{}\" png=\"{}\" txt=\"{}\" \
enter_matches_press={} :: {} ::",
        DOUBLE_CLICK_MS,
        if clock_live { "live" } else { "dead" },
        leg_agree,
        w_gesture, w_jitter, w_slow,
        DOUBLE_CLICK_MS, w_edge,
        DOUBLE_CLICK_MS + 1, w_past,
        out_dir, out_elf, out_png, out_txt,
        leg_parity,
        if ok { "PASS" } else { "FAIL" }
    );
}

/// FILEOPEN (FILEVIEW2, boot 18 "tried to open a txt file but nothing happens") — drive the REAL Quarry
/// open path (`run_act(Act::Text(..))` -> latch -> [`service`] drain) for a file at `/` and one under the
/// user's home, and assert a window was minted each time: root -> viewer, home -> editor.
/// `:: FILEOPEN: root=viewer home=editor windows=2 -> PASS ::` (registered as `tests fileopen`).
#[cfg(all(feature = "witness", feature = "wc"))]
pub fn fileopen_selftest() {
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL};
    let mt = crate::shell::vfs_mount_table();
    let root = String::from("/FILEOPEN.TXT");
    let home_dir = crate::video::textedit::home_dir();
    let home = alloc::format!("{}FILEOPEN.TXT", home_dir);
    let _ = mt.create(home_dir.trim_end_matches('/'), NodeKind::Dir, KERNEL_PRINCIPAL);
    let body = b"fileopen fixture\nsecond line\n";
    let mut staged = [false; 2];
    // FIXTURESAFE (SR10275): the two names are this run's (exclusive creates, fs::fixture::Fx::names_in) or the fixture
    // SKIPs; a /FILEOPEN.TXT or <home>/FILEOPEN.TXT already there is left as it is (both were unlinked first).
    if let Some(p) = [&root, &home].into_iter().find(|p| crate::fs::fixture::taken(&mt, p)) {
        serial_println!(":: FILEOPEN: root=none home=none windows=0 staged=00 -> SKIP reason={} ::", crate::fs::fixture::taken_why(&mt, p));
        return;
    }
    let mut fx = crate::fs::fixture::Fx::names_in("/", KERNEL_PRINCIPAL);
    for (i, p) in [&root, &home].iter().enumerate() {
        staged[i] = fx.file_at(&mt, p, body);
    }
    let mut windows = 0usize;
    let mut root_v = false;
    let mut home_e = false;
    if staged[0] {
        run_act(Act::Open { opener: String::from("textedit"), path: root.clone(), mime: String::from(crate::fs::filetype::TEXT_PLAIN) });
        service();
        root_v = crate::video::fileview::is_open() && crate::video::fileview::shown() == root && !crate::video::textedit::is_open();
        if root_v { windows += 1; }
    }
    if staged[1] {
        run_act(Act::Open { opener: String::from("textedit"), path: home.clone(), mime: String::from(crate::fs::filetype::TEXT_PLAIN) });
        service();
        home_e = crate::video::textedit::is_open() && crate::video::textedit::may_edit(&home);
        if home_e { windows += 1; }
    }
    crate::video::fileview::close();
    crate::video::textedit::close();
    let _ = fx.close(&mt);
    let ok = root_v && home_e && windows == 2;
    serial_println!(
        ":: FILEOPEN: root={} home={} windows={} staged={}{} -> {} ::",
        if root_v { "viewer" } else { "none" },
        if home_e { "editor" } else { "none" },
        windows, staged[0] as u8, staged[1] as u8,
        if ok { "PASS" } else { "FAIL" }
    );
}

// FILETYPE M3 (B307): the ONE opener dispatch — a child module so it reaches `launch`, `JOBS` and
// `Act` without widening them. CHARTER in its header.
#[path = "openers.rs"]
pub mod openers;

// QUARRY2 (B336): the list view's columns, header sort and their preference — a child module like
// `ops`/`openers`, so it reaches the model and the painter's helpers without widening them.
#[path = "columns.rs"]
pub mod columns;
/// GLASSEYES (B343): Quarry's row, or `wm::WIN_NONE` — the state-shot mask places its volatile columns from it.
pub fn win_id() -> wm::WinId {
    WIN.load(Ordering::Relaxed)
}

// ── KERNELFONT2 (rmbp-ledger B363) M4 — repaint once when the faces load ───────────────────────────────────────────
// A window's surface is cached RAM its owner paints; the wm only re-composites it. So when `video::text` loads the
// faces (the first service pass that finds the volume) or restyles them, a damage of the panel shows the OLD pixels
// again. The epoch `video::text` bumps is compared here, on the pass that loaded them, and each owner repaints.
static FONT_SEEN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// FONTLOCKBUSY: `text::contended` as the last pass read it.
static BUSY_SEEN: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

pub fn font_repaint_pass() {
    let e = crate::video::text::epoch() ^ (crate::video::theme::epoch() << 20); // APPEARANCE (B408): a theme switch repaints the same windows once (`video::appearance`)
    // FONTLOCKBUSY (SR10546): a word was drawn in the bitmap face since the last pass; every window is painted again now,
    // the strips by their own signature (`strip::wall_gen`). A repaint that finds the lock busy too is seen by the next pass.
    let busy = crate::video::text::contended();
    let fell = BUSY_SEEN.swap(busy, Ordering::AcqRel) != busy;
    if e == 0 || (FONT_SEEN.swap(e, Ordering::AcqRel) == e && !fell) {
        return;
    }
    if fell {
        serial_println!("[kfont] bitmap face: the font lock was busy n={}, painted again", busy);
        let _ = wm::damage_intersecting(0, 0, 1 << 16, 1 << 16); // the title bars
    }
    repaint();
    crate::video::settings::font_repaint();
    crate::video::activity::font_repaint();
    crate::video::fileview::font_repaint();
    crate::video::textedit::font_repaint();
    #[cfg(feature = "login")]
    crate::video::crystal::login::font_repaint();
    #[cfg(all(target_arch = "x86_64", feature = "wc", feature = "instgui"))]
    crate::video::instgui::font_repaint();
    let rows = crate::video::fbcon::font_repaint();
    serial_println!(
        "[kfont] repaint epoch={} console_rows={} win=boot-log routed={} windows=quarry,settings,activity,fileview,textedit{}{} face={}",
        e,
        rows, crate::video::fbcon::console_is_routed() as u8,
        if cfg!(feature = "login") { ",login" } else { "" },
        if cfg!(all(target_arch = "x86_64", feature = "wc", feature = "instgui")) { ",instgui" } else { "" },
        crate::video::text::face_name(crate::video::text::Face::Ui)
    );
}

/// DOCK2 (B394) — open (or raise) Quarry AT `dir`: the dock's Trash tile and its tile menu's Show in Quarry. Called
/// from the dock's service pass, never from the click router (it reads directories). Returns whether a window shows it.
pub fn open_at(dir: &str) -> bool {
    open();
    if !is_open() {
        return false;
    }
    if let Some(m) = MODEL.lock().as_mut() {
        m.navigate(dir);
    }
    repaint();
    wm::focus_changed(OWNER);
    true
}

// ATTRCOLUMNS (B402): the attribute columns (Add column…, typed cells, sort, edit in place, `una:view`) and Get Info —
// child modules like `columns`, so they reach the model and the painter's helpers without widening them.
#[path = "attrcols.rs"]
pub mod attrcols;
#[path = "getinfo.rs"]
pub mod getinfo;

// ── QUARRY3 (rmbp-ledger B413, MACPARITY row 27) — sidebar, toolbar + path bar, icon view, Quick Look ─────────────
// Child modules like `columns`/`ops`/`openers`: they reach the model and the painter's helpers without widening them.
// The hooks are one call each on lines above (bar_h, tree_pane, show, repaint_locked, key_route, press_route, service).
#[path = "sidebar.rs"]
pub mod sidebar;
#[path = "toolbar.rs"]
pub mod toolbar;
#[path = "iconview.rs"]
pub mod iconview;
#[path = "quicklook.rs"]
pub mod quicklook;
/// STRIACUT (SR10301): a film's first picture and facts, made by the media program.
#[cfg(all(feature = "stria", any(target_arch = "x86_64", all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0")))))]
pub mod poster;
/// A build that carries no media program, or no ring 3: the card shows what the volume's attributes say.
#[cfg(not(all(feature = "stria", any(target_arch = "x86_64", all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0"))))))]
pub mod poster {
    use alloc::{string::String, vec::Vec};
    pub struct Poster {
        pub lines: Vec<String>,
        pub w: usize,
        pub h: usize,
        pub px: Vec<u32>,
    }
    pub fn landed() -> u32 { 0 }
    pub fn with<R>(_: &(&str, u64, i64), _: usize, _: usize, _: bool, f: impl FnOnce(&Poster) -> R) -> Option<R> {
        Some(f(&Poster { lines: Vec::new(), w: 0, h: 0, px: Vec::new() }))
    }
    #[allow(dead_code)] // the shape of poster.rs's
    pub enum Facts { Wait, Made(Vec<String>), No(&'static str), NoProgram(&'static str) }
    pub fn facts(_: &(&str, u64, i64)) -> Facts { Facts::NoProgram("no-media-program-in-this-build") }
    pub fn service() {}
}

/// QUARRY3 — the keys the new furniture takes before the list's own: the search field while it holds the keyboard,
/// Quick Look (Space, Esc, the arrows while the panel shows), the icon grid's arrows, then `<` `>` `v` `/`.
fn q3_key(c: u8) -> bool {
    toolbar::key_search(c) || quicklook::key(c) || (toolbar::view() == toolbar::View::Icons && iconview::key(c)) || (toolbar::view() == toolbar::View::Columns && millercols::key(c)) || toolbar::key(c)
}

/// QUARRY3 — a press the new furniture takes before the panes: toolbar and path bar, sidebar, the icon grid.
/// NAVTRAVEL (B841): every branch runs under the router's Door carrying its travel word, so a cold navigation is read
/// off MODEL (livedir.rs tail) and installs as the same TRAVEL or visit its synchronous path records.
fn q3_press(m: &mut Model, sx: usize, sy: usize) -> Option<Act> {
    use livedir::{Door, Travel};
    if let Some(a) = {
        let _door = Door::travel(Travel::PathBar);
        toolbar::press(m, sx, sy)
    } {
        return Some(a);
    }
    if let Some(a) = {
        let _door = Door::travel(Travel::Sidebar);
        sidebar::press(m, sx, sy)
    } {
        return Some(a);
    }
    if toolbar::view() == toolbar::View::Icons {
        let _door = Door::travel(Travel::Icons);
        return iconview::press(m, sx, sy);
    }
    if toolbar::view() == toolbar::View::Columns {
        let _door = Door::travel(Travel::Columns);
        return millercols::press(m, sx, sy);
    }
    None
}

/// QUARRY3 — paint over the finished panes: the icon grid (Icons view), the sidebar, the toolbar and path bar.
fn q3_paint(m: &Model, px: &mut [u32], li: Rect) {
    if toolbar::view() == toolbar::View::Icons {
        iconview::paint(m, px, li);
    }
    if toolbar::view() == toolbar::View::Columns {
        millercols::paint(m, px, li);
    }
    sidebar::paint(m, px);
    toolbar::paint(m, px);
    #[cfg(feature = "unafs")]
    jobs_status(m, px); // JOBSUI (B511): under `/jobs`, the four counts on the path bar's status line
    dragdrop::paint(m, px); // DRAGDROP (B440): the hovered target's outline
}

// ── JOBSUI (rmbp-ledger B511) — the jobs counts on QUARRY3's status line ─────────────────────────────────────
// Peter (2026-10-07): "what happened to the new jobs queue?". Quarry already lists `/jobs/...` as folders; with
// no handler window open, the window that shows the folder shows the four counts (`fs::jobs::status_text`:
// `jobs records=<n> claims=<n> ledger=<n> queue=<n>`, or `jobs scanning...` while the scan is pending — never
// zeros), right-aligned on the path bar row, whenever the folder shown is `/jobs` or under it.
// Wire (once per change): `[jobsui] quarry status=<pending|landed> text=<the line drawn>`.

/// What the status line last drew: 0 = nothing (not under `/jobs`), 1 = the pending line, 2 = the counts.
#[cfg(feature = "unafs")]
static JOBS_DRAWN: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

#[cfg(feature = "unafs")]
fn under_jobs(cwd: &str) -> bool {
    cwd == jobs_core::ROOT || cwd.strip_prefix(jobs_core::ROOT).is_some_and(|r| r.starts_with('/'))
}

#[cfg(feature = "unafs")]
fn jobs_status(m: &Model, px: &mut [u32]) {
    if !under_jobs(&m.cwd) || toolbar::search_active() {
        JOBS_DRAWN.store(0, Ordering::Relaxed);
        return;
    }
    let g = &m.geom;
    let l = toolbar::layout(g);
    let line = crate::fs::jobs::status_text();
    let cw = g.cell_w().max(1);
    let w = line.len() * cw;
    // The path's own segments and any activation status ride the left; the counts take the right, only where free.
    let path_end = toolbar::segments(&m.cwd, PAD(), cw).last().map_or(PAD(), |s| s.1);
    let tail = m.status.as_ref().map_or(0, |s| (s.len() + 5) * cw);
    let x = g.w.saturating_sub(PAD() + w);
    if x < path_end + tail + 2 * cw {
        return;
    }
    let py = l.path.y + l.path.h.saturating_sub(g.cell_h()) / 2;
    text(px, g, x, py, line.as_bytes(), g.w - PAD(), theme::text_secondary());
    let now = if crate::fs::jobs::counts().is_some() { 2 } else { 1 };
    if JOBS_DRAWN.swap(now, Ordering::Relaxed) != now {
        serial_println!("[jobsui] quarry status={} text={}", if now == 2 { "landed" } else { "pending" }, line);
    }
}

/// The pending line was drawn and the scan has since landed: repaint once so the counts replace it.
#[cfg(feature = "unafs")]
fn jobs_status_service() {
    if JOBS_DRAWN.load(Ordering::Relaxed) == 1 && crate::fs::jobs::counts().is_some() {
        JOBS_DRAWN.store(0, Ordering::Relaxed); // the repaint draws (and says) the counts, or nothing when closed
        repaint();
    }
}

/// `tests quarry3` registration (rides `fs::filetype::ensure_tests`, no tests.rs line).
pub fn quarry3_tests() {
    crate::tests::register("quarry3", quarry3_selftest); dragdrop::tests(); livedir::tests(); // DRAGDROP (B440): `tests dragdrop`
    millercols::register(); // COLUMNSVIEW (B436): `tests columnsview` rides this registration
    crate::tests::register("quarryio", columns::quarryio_selftest); // QUARRYIO (B660): `tests quarryio` rides it too (no tests.rs line)
}

/// M6 — `tests quarry3`, over the live table and the test-f set:
///
/// `:: QUARRY3: sidebar=ok toolbar=ok views=list,icons search=ok quicklook=<n>/24 -> PASS :: …`
///
/// * sidebar — the rows re-derive: six favorites, at least one location, every location a directory;
/// * toolbar — a [`toolbar::History`] visits/back/forward round trip, and the path bar's segments invert;
/// * views — an off-glass model on the test-f directory paints in both views, and every icon's centre hits it;
/// * search — `TEST` through the name search finds the test-f samples;
/// * quicklook — every sample previews; PASS needs every sample whose opener this build carries drawn by it.
pub fn quarry3_selftest() {
    let mut fails: Vec<&str> = Vec::new();
    // sidebar
    sidebar::refresh(true);
    let rows = sidebar::rows();
    let favs = rows.iter().filter(|e| !e.path.is_empty() && !e.path.starts_with(crate::fs::bootdisk::VOLUMES)).count();
    let fav_ok = rows.iter().filter(|e| e.present && !e.path.starts_with(crate::fs::bootdisk::VOLUMES)).count();
    let locs: Vec<String> = rows.iter().filter(|e| e.path.starts_with(crate::fs::bootdisk::VOLUMES)).map(|e| e.label.clone()).collect();
    let sidebar_ok = favs >= 6 && !locs.is_empty(); // DRAGDROP (B440): the six built in, plus any the user dropped
    if !sidebar_ok {
        fails.push("sidebar");
    }
    sidebar::witness();
    // toolbar
    let mut h = toolbar::History::default();
    h.visit("/a");
    h.visit("/a/b");
    h.visit("/a/b/c");
    let hist_ok = h.back().as_deref() == Some("/a/b") && h.back().as_deref() == Some("/a") && h.can_forward() && h.forward().as_deref() == Some("/a/b") && {
        h.visit("/x");
        !h.can_forward() && h.back().as_deref() == Some("/a/b")
    };
    let segs = toolbar::segments("/volumes/UnaOS/apps", 10, 7);
    let seg_ok = segs.len() == 4 && segs[2].3 == "/volumes/UnaOS" && segs.iter().all(|s| toolbar::segments("/volumes/UnaOS/apps", 10, 7).iter().filter(|t| s.0 >= t.0 && s.0 < t.1).count() == 1);
    let toolbar_ok = hist_ok && seg_ok;
    if !toolbar_ok {
        fails.push("toolbar");
    }
    // views + quicklook over the test-f set
    let mt = crate::shell::vfs_mount_table();
    let dir = crate::fs::volumes::TESTF_DIRS.iter().copied().find(|d| mt.stat(d).is_ok());
    let mut views = String::from("skip(no-test-f)");
    let mut ql = (0usize, 0usize, Vec::new());
    let total = crate::fs::volumes::TESTF_CLAIMED.len();
    if let Some(dir) = dir {
        views = match geometry(crate::ui::px(1920), crate::ui::px(1200)) {
            None => String::from("FAIL(no-geometry)"),
            Some(g) => {
                let mut m = Model::new(g);
                m.navigate(dir);
                let mut px: Vec<u32> = alloc::vec![0; g.w * g.h];
                repaint_locked(&m, &mut px);
                let list_ink = px.iter().filter(|&&p| p != theme::surface_content()).count();
                let li = g.list_pane().inner();
                let drawn = iconview::paint(&m, &mut px, li);
                let all_hit = (0..drawn).all(|i| iconview::centre_of(&g, li, m.list.len(), m.list_scroll, i).and_then(|(x, y)| iconview::hit(&g, li, m.list.len(), m.list_scroll, x, y)) == Some(i));
                serial_println!("[quarry3] views list_ink={} icons_drawn={} of={} hit_roundtrip={}", list_ink, drawn, m.list.len(), all_hit);
                if list_ink > 0 && drawn > 0 && all_hit { String::from("list,icons") } else { String::from("FAIL") }
            }
        };
        ql = quicklook::preview_set(dir, &crate::fs::volumes::TESTF_CLAIMED);
    }
    if views.starts_with("FAIL") {
        fails.push("views");
    }
    // search
    let t0 = crate::arch::ms();
    let (hits, src, dirs) = toolbar::search_names("TEST.", 64);
    let found = hits.iter().filter(|(p, _)| p.contains("test-f/TEST.")).count();
    let search_ok = found > 0;
    serial_println!("[quarry3] search q=TEST. hits={} test_f={} src={} dirs={} ms={}", hits.len(), found, src, dirs, crate::arch::ms().saturating_sub(t0));
    // UIREDS26 (B587): the search leg's targets ARE the test-f samples (it counts hits under `test-f/`); with no test-f
    // directory it has nothing to find, exactly as `views` above has nothing to paint — said, not failed.
    let search_word = if search_ok { "ok" } else if dir.is_none() { "skip(no-test-f)" } else { "FAIL" };
    if search_word == "FAIL" {
        fails.push("search");
    }
    let (viewer, routed, owed) = ql;
    let ql_ok = dir.is_some() && viewer >= routed;
    if !ql_ok {
        fails.push("quicklook");
    }
    let ok = |b: bool| if b { "ok" } else { "FAIL" };
    serial_println!(
        ":: QUARRY3: sidebar={} toolbar={} views={} search={} quicklook={}/{} -> {} :: favorites={}/{} locations={} search_src={} routed={} owed={} ::",
        ok(sidebar_ok),
        ok(toolbar_ok),
        views,
        search_word,
        viewer,
        total,
        if fails.is_empty() { "PASS" } else { "FAIL" },
        fav_ok,
        favs,
        if locs.is_empty() { String::from("-") } else { locs.join(",") },
        src,
        routed,
        if owed.is_empty() { String::from("-") } else { owed.join(",") }
    );
}

// FOLDERVIEW (B424): a folder remembers its view in attributes on the folder (`una:view.mode/.columns/.sort/.frame`),
// inherits its parent's, and Quarry's `View` menu carries Use as Default / Reset to Default — a child like `attrcols`.
#[path = "folderview.rs"]
pub mod folderview;
// FILETYPES (B423): Open With… — every registrant of the selected file's type (a child module like `getinfo`).
#[path = "openwith.rs"]
pub mod openwith;
// COLUMNSVIEW (rmbp-ledger B436, MACPARITY row 27): the third view, Miller columns — a child like `iconview`; its
// hooks are the view switcher's dispatch in `q3_key` / `q3_press` / `q3_paint` and its service in `quicklook::service`.
#[path = "millercols.rs"]
pub mod millercols;

/// Log Out: a preview asked for, and the first of Empty Trash's two presses, are not the next person's.
pub fn session_end() {
    quicklook::session_end();
    millercols::session_end();
    ops::session_end();
}
// DRAGDROP (rmbp-ledger B440, MACPARITY row 18) — Quarry as the drag session's first participant (`video::dnd`).
#[path = "dragdrop.rs"]
pub mod dragdrop;

// QUARRYLIVE (rmbp-ledger B494): the live relist, the list view's disclosure triangle, the tree double-click.
#[path = "livedir.rs"]
pub mod livedir;

// ── UNPLUG (rmbp-ledger B703) — a window over a volume that left ────────────────────────────────

/// The marked state's spelling in the list pane (`Model::err`): the window shows `Removed: <name>` in place.
const REMOVED: &str = "Removed: ";

/// The removed volume this window is marked over, if any.
fn removed_of(m: &Model) -> Option<&str> {
    m.err.as_deref().and_then(|e| e.strip_prefix(REMOVED))
}

/// A click on a marked window closes it. `false` = not marked (the press routes as before).
fn removed_click() -> bool {
    let name = {
        let g = MODEL.lock();
        match g.as_ref().and_then(removed_of) {
            Some(n) => String::from(n),
            None => return false,
        }
    };
    serial_println!("[quarry] removed close vol={}", name);
    close();
    true
}

/// `tests unplug`: open Quarry on `path` (the volume). `false` = no window this boot.
pub fn unplug_open(path: &str) -> bool {
    open_at(path)
}

/// `tests unplug`: the live relist the service pass runs on a generation move (no settle wait), then the
/// volume the window is marked over.
pub fn unplug_mark() -> Option<String> {
    let mut g = MODEL.lock();
    let m = g.as_mut()?;
    let _ = livedir::relist(m);
    removed_of(m).map(String::from)
}

/// `tests unplug`: the click — the same arm `press_route` takes. `true` = the marked window closed.
pub fn unplug_click() -> bool {
    removed_click() && !is_open()
}

// UNDOMOVE (rmbp-ledger B716): the one undo journal — every namespace verb's inverse; ⌘Z / ⌘⇧Z are the keymap rows `Action::Undo` / `Action::Redo`, reaching it through `ops::action`.
#[path = "undo.rs"]
pub mod undo;

// ── FILESEARCH2 (rmbp-ledger B745, BP-video-36) — the reveal selects ─────────────────────────────

/// The Launcher's Shift-Return (`launcher::filesearch::pick`, its service pass): open (or raise) Quarry AT `dir` —
/// [`open_at`]'s path — AND select `leaf` in the list through the selection model (`list_sel`, the list pane given the
/// keyboard, `settle` scrolls it into view). `(shown, selected)`: `selected` = the row under the selection after the
/// settle IS `leaf` (a name past `MAX_LIST`, or gone, selects nothing and says so).
pub fn open_at_select(dir: &str, leaf: &str) -> (bool, bool) {
    open();
    if !is_open() {
        return (false, false);
    }
    let selected = match MODEL.lock().as_mut() {
        Some(m) => {
            m.navigate(dir);
            select_leaf(m, leaf)
        }
        None => false,
    };
    repaint();
    wm::focus_changed(OWNER);
    (true, selected)
}

/// Select `leaf` in the open folder's list (its exact name first, then ASCII case-insensitive for a FAT name).
fn select_leaf(m: &mut Model, leaf: &str) -> bool {
    let at = m.list.iter().position(|e| e.name == leaf).or_else(|| m.list.iter().position(|e| e.name.eq_ignore_ascii_case(leaf)));
    let Some(i) = at else { return false };
    m.list_sel = i;
    m.focus = Pane::List;
    m.settle();
    m.list.get(m.list_sel).is_some_and(|e| e.name.eq_ignore_ascii_case(leaf))
}

// QUARRYLAUNCH (rmbp-ledger B754; BP-ring3-18) — TAIL-APPENDED, so no line above moves. `tests oneinstance`'s
// `quarry_launch=` leg drives the double-click's own body ([`launch`]) on a program that is already running: with the
// gate armed the launch spawns with argv `[path]`, so the gate raises the instance and the reply is its text.
/// [`launch`] for the fixture (witness builds only).
#[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc"))]
pub fn launch_probe(path: &str) -> String {
    launch(path, None)
}

// ── SCROLLVIEW (rmbp-ledger B764) — the list pane on wm's one scroll model — TAIL-APPENDED ─────────────────────────
// The list registers a `wm::ScrollView` from every full paint ([`list_register`]): viewport = the body rows (below
// the header, left of the gutter), extent = rows x pitch, line = the row pitch (so every offset is a whole row and
// `list_scroll = off / row_h`), gutter = `SBW()` (the width `columns::layout_with` already reserves). `wm` routes the
// wheel, the gutter press and the thumb drag to `wm::scroll_by`, which calls [`list_scrolled`]: under MODEL then
// SURF (repaint's order) it applies the offset with the selection pull the old wheel arm made ([`list_pull`]),
// runs `wm::scroll_blit` on the surface and paints ONLY the uncovered rows (+ the old and new selection rows when the
// pull moved it) through [`list_rows_paint`], then the bar, then presents the viewport rows. A step it cannot blit
// exactly — another view than List, an error line, Get Info / Open With / the column menu up, a drag hovering, or a
// model that is not the picture the step started from — is one full repaint instead (`repaint_px` says so).

/// The list's offset (in rows) applied: the selection pulled inside the viewport (`max` then `min`, never `clamp`).
fn list_pull(m: &mut Model, next: usize) {
    let vis = m.list_visible();
    m.list_scroll = next;
    m.list_sel = m.list_sel.max(next).min((next + vis).saturating_sub(1));
    m.settle();
}

/// The list's model for this picture: `(view, gutter_w)`, or `None` when the List view's rows fit (no model).
fn list_view(m: &Model) -> Option<(wm::ScrollView, usize)> {
    let g = m.geom;
    let (rh, lvis, len) = (g.row_h(), m.list_visible(), m.list.len());
    if toolbar::view() != toolbar::View::List || m.err.is_some() || rh == 0 || lvis == 0 || len <= lvis {
        return None;
    }
    let li = g.list_pane().inner();
    let vp = (li.x, li.y + rh, li.w.saturating_sub(SBW()), lvis * rh);
    Some((wm::ScrollView { offset: m.list_scroll * rh, extent: len * rh, viewport: vp, line: rh }, SBW()))
}

/// Register (or drop) one pane's model after a full paint, and paint its bar into the gutter.
fn pane_register(id: wm::WinId, pane: u8, v: Option<(wm::ScrollView, usize)>, f: wm::ScrollFn, px: &mut [u32], stride: usize, ground: u32) {
    match v {
        Some((v, gw)) => {
            if wm::scroll_set(id, pane, v, gw, ground, f) {
                wm::scrollbar_paint(id, pane, px, stride);
            }
        }
        None => wm::scroll_drop(id, pane),
    }
}

/// SCROLLPANES (B777): every pane's model after a full paint — the content pane as the view shows it (List rows,
/// the Icons grid, the Columns focus pane), the tree and the sidebar (SIDEBARWHEEL B792; its ground is the window's),
/// then every on-glass Columns slot (MILLERWHEEL B798: pane `PANE_COL0 + slot`, registered or dropped each paint).
fn panes_register(id: wm::WinId, m: &Model, px: &mut [u32]) {
    if id == wm::WIN_NONE {
        return;
    }
    let (v, f): (Option<(wm::ScrollView, usize)>, wm::ScrollFn) = match toolbar::view() {
        toolbar::View::Icons => (grid_view(m), grid_scrolled),
        toolbar::View::Columns => (cols_view(m), cols_scrolled),
        _ => (list_view(m), list_scrolled),
    };
    pane_register(id, PANE_CONTENT, v, f, px, m.geom.w, theme::surface_content());
    pane_register(id, PANE_TREE, tree_view(m), tree_scrolled, px, m.geom.w, theme::surface_content());
    pane_register(id, PANE_SIDEBAR, sidebar::view(&m.geom), side_scrolled, px, m.geom.w, theme::surface_window());
    let cv = if toolbar::view() == toolbar::View::Columns { millercols::col_views(m) } else { [None; COL_SLOTS] };
    for (s, v) in cv.into_iter().enumerate() {
        pane_register(id, PANE_COL0 + s as u8, v, COL_FNS[s], px, m.geom.w, theme::surface_content());
    }
}

/// Paint body rows `[r0, r1)` of the viewport (view-relative) exactly as a full paint draws them: the ground, then
/// `columns::paint_list` aimed at those rows (its header lands on the band above them and is put back). Returns
/// the pixels painted.
fn list_rows_paint(m: &mut Model, px: &mut [u32], r0: usize, r1: usize) -> usize {
    let g = m.geom;
    let (rh, lvis) = (g.row_h(), m.list_visible());
    let (r0, r1) = (r0.min(lvis), r1.min(lvis));
    if r0 >= r1 || rh == 0 {
        return 0;
    }
    let li = g.list_pane().inner();
    let lsb = if m.list.len() > lvis { SBW() } else { 0 };
    let y0 = li.y + rh + r0 * rh;
    let y1 = li.y + rh + r1 * rh;
    if y1 * g.w > px.len() {
        return 0;
    }
    let vw = li.w.saturating_sub(lsb);
    fill(px, &g, li.x, y0, vw, y1 - y0, theme::surface_content());
    let hy = y0 - rh;
    let saved: Vec<u32> = px[hy * g.w..y0 * g.w].to_vec();
    let keep = m.list_scroll;
    m.list_scroll = keep + r0;
    let _ = columns::paint_list(m, px, Rect { x: li.x, y: hy, w: li.w, h: li.h }, lsb, r1 - r0);
    m.list_scroll = keep;
    px[hy * g.w..y0 * g.w].copy_from_slice(&saved);
    (y1 - y0) * vw
}

/// The step on the model and the surface, nothing else: the pull, the one rect-scoped blit, the strip rows, and the
/// selection rows the pull changed. Returns the pixels painted. The probe drives this same body.
fn list_step_core(m: &mut Model, px: &mut [u32], st: &wm::ScrollStep) -> usize {
    let rh = m.geom.row_h().max(1);
    let old_sel = m.list_sel;
    list_pull(m, st.off / rh);
    if st.moved == 0 {
        return 0;
    }
    let _ = wm::scroll_blit(px, m.geom.w, st);
    let body_y = st.viewport.1;
    let (s0, s1) = st.strip;
    let (r0, r1) = ((s0 - body_y) / rh, (s1 - body_y).div_ceil(rh));
    let mut n = list_rows_paint(m, px, r0, r1);
    for r in sel_rows(old_sel, m.list_sel, m.list_scroll, m.list_visible(), r0, r1) {
        n += list_rows_paint(m, px, r, r + 1);
    }
    n
}

/// Can the step be blitted, or does it need a full repaint? (An overlay over the body would move with the band.)
fn list_strip_ok(m: &Model, st: &wm::ScrollStep) -> bool {
    let rh = m.geom.row_h();
    toolbar::view() == toolbar::View::List
        && m.err.is_none()
        && m.list_scroll * rh == st.was
        && list_view(m).is_some_and(|(v, _)| v.viewport == st.viewport)
        && overlay_free(m)
}

/// The list's `wm::ScrollFn`: wm moved the model; apply it under Quarry's own locks (MODEL, then SURF).
fn list_scrolled(id: wm::WinId, st: &wm::ScrollStep) -> usize {
    pane_step(id, PANE_CONTENT, st, list_strip_ok, list_step_core, |m, st| list_pull(m, st.off / m.geom.row_h().max(1)))
}

/// SCROLLPANES (B777): what nothing may be painted over for a pane's band to be blitted — the inspector, Open With,
/// the column menu, a drag's hover outline, the context menu / inline edit field (`ops::overlay_up`) and the marks
/// (`dragdrop::marks_up`). Every Quarry pane's `*_strip_ok` asks it.
fn overlay_free(m: &Model) -> bool {
    !getinfo::is_up()
        && !openwith::is_up()
        && !attrcols::menu_up()
        && crate::video::dnd::hover().is_none()
        && !ops::overlay_up()
        && !dragdrop::marks_up(m)
}

/// THE Quarry half of a step, for every pane (SCROLLVIEW's `list_scrolled` body, keyed): under MODEL then SURF, the
/// pane's strip body when `ok` says the band can move (`core`: pull, blit, strip), else the pane's offset applied
/// (`pull`) and one full repaint; then the pane's bar, then the present (the viewport rows, or the window).
fn pane_step(
    id: wm::WinId,
    pane: u8,
    st: &wm::ScrollStep,
    ok: fn(&Model, &wm::ScrollStep) -> bool,
    core: fn(&mut Model, &mut [u32], &wm::ScrollStep) -> usize,
    pull: fn(&mut Model, &wm::ScrollStep),
) -> usize {
    let mut guard = MODEL.lock();
    let Some(m) = guard.as_mut() else { return 0 };
    let mut surf = SURF.lock();
    if surf.is_empty() {
        return 0;
    }
    let _paint = columns::PaintMark::new();
    let (w, h) = (m.geom.w, m.geom.h);
    let full = !ok(m, st);
    let n = {
        let px: &mut [u32] = &mut surf[..];
        let n = if full {
            pull(m, st);
            repaint_locked(m, px);
            w * h
        } else {
            core(m, px, st)
        };
        if full {
            for p in [PANE_CONTENT, PANE_TREE, PANE_SIDEBAR].into_iter().chain(PANE_COL0..PANE_COL0 + COL_SLOTS as u8) {
                wm::scrollbar_paint(id, p, px, w); // the repaint laid the ground over every gutter (MILLERWHEEL B798: the columns' too)
            }
        } else {
            wm::scrollbar_paint(id, pane, px, w);
        }
        n
    };
    drop(surf);
    drop(guard);
    let (_, vy, _, vh) = st.viewport;
    let _ = if full { wm::present(id) } else { wm::present_rows(id, vy, vy + vh) };
    PAINTS.fetch_add(1, Ordering::Relaxed);
    n
}

/// `tests scrollview`'s Quarry leg: a 200-row list painted offscreen, then scrolled through the live step body
/// ([`list_step_core`]: the blit, the strip, the selection rows) by down 3, down 7, up 5, a jump past a viewport,
/// the two clamps and up 3 rows; after every step the viewport is compared pixel for pixel with a full paint of the
/// same model. `Ok(steps)` = every step exact; `Err(why)` = the first that was not.
pub fn scrollview_probe() -> Result<usize, &'static str> {
    let sz = crate::video::metrics::size;
    let g = geometry(sz(1024), sz(768)).ok_or("geometry declined 1024x768")?;
    let mut m = Model {
        geom: g,
        hover: Hover::None,
        tree: Vec::new(),
        tree_sel: 0,
        tree_scroll: 0,
        cwd: String::from("/scrollview"),
        list: (0..200u64).map(|k| DirEnt { name: alloc::format!("ROW{:04}.TXT", k), kind: NodeKind::File, size: k * 37, mtime: None }).collect(),
        list_truncated: false,
        list_sel: 1,
        list_scroll: 0,
        focus: Pane::List,
        err: None,
        mounts: Vec::new(),
        cache: Vec::new(),
        cache_gen: 0,
        reads: 0,
        hits: 0,
        read_cycles: 0,
        click_ms: 0,
        click_row: 0,
        click_pane: Pane::List,
        status: None,
    };
    let (rh, lvis, len) = (g.row_h(), m.list_visible(), m.list.len());
    if lvis < 4 || len <= lvis {
        return Err("viewport too short for the leg");
    }
    let li = g.list_pane().inner();
    let vp = (li.x, li.y + rh, li.w - SBW(), lvis * rh);
    let mut view = wm::ScrollView { offset: 0, extent: len * rh, viewport: vp, line: rh };
    let mut a: Vec<u32> = Vec::new();
    let mut b: Vec<u32> = Vec::new();
    if a.try_reserve_exact(g.w * g.h).is_err() || b.try_reserve_exact(g.w * g.h).is_err() {
        return Err("oom");
    }
    a.resize(g.w * g.h, 0);
    b.resize(g.w * g.h, 0);
    list_rows_paint(&mut m, &mut a, 0, lvis);
    let rows: [isize; 7] = [3, 7, -5, lvis as isize + 2, -1000, 1000, -3];
    for (k, &dr) in rows.iter().enumerate() {
        let st = view.step(dr * rh as isize);
        view.offset = st.off;
        let painted = list_step_core(&mut m, &mut a, &st);
        if st.blit_px > 0 && painted > st.blit_px + (st.strip.1 - st.strip.0) * vp.2 + 2 * rh * vp.2 {
            return Err("a step painted more than its strip and the two selection rows");
        }
        b.iter_mut().for_each(|p| *p = 0);
        list_rows_paint(&mut m, &mut b, 0, lvis);
        for y in vp.1..vp.1 + vp.3 {
            let o = y * g.w;
            if a[o + vp.0..o + vp.0 + vp.2] != b[o + vp.0..o + vp.0 + vp.2] {
                serial_println!("[scrollview] quarry step={} dr={} off={} row y={} differs from the full paint", k, dr, st.off, y);
                return Err("the blitted list differs from a full paint");
            }
        }
    }
    Ok(rows.len())
}

// ── SCROLLPANES (rmbp-ledger B777) — the tree, the Icons grid and the Columns focus pane on wm's one model ─────────
// SCROLLVIEW (B764) put the list on `wm::ScrollView`; the other three scrolling panes join it here, keyed by pane
// (wm's table is `(window, pane)`): the content pane ([`PANE_CONTENT`]: List rows, the Icons grid or the Columns focus
// pane, whichever the view shows) and the tree ([`PANE_TREE`]). Each is one `*_view` (the model from the picture),
// one `*_step_core` (pull, `wm::scroll_blit`, the strip rows through the pane's ONE row painter, the selection rows the
// pull changed) and one `*_strip_ok` (else [`pane_step`]'s full repaint); the ScrollFn is [`pane_step`] keyed.
// Their own wheel and gutter arithmetic is gone: the live wheel, gutter press and thumb drag are wm's, and the
// fixture-facing `wheel_scroll_view` steps the same model ([`rows_step`]).

/// The window's content pane (List / Icons / Columns) and its tree, as wm's pane keys.
const PANE_CONTENT: u8 = 0;
const PANE_TREE: u8 = 1;
/// SIDEBARWHEEL (B792): the sidebar (Favorites, Locations) above the tree.
const PANE_SIDEBAR: u8 = 2;
/// MILLERWHEEL (B798): the Columns view's on-glass column at slot `s` (leftmost shown = 0) is pane `PANE_COL0 + s`
/// (the focus column stays [`PANE_CONTENT`]: its model is the list's). `COL_SLOTS` bounds it by the column count: the
/// surface is at most `CEIL_W` (1152 base px) wide and a list column at least 160 (`millercols::col_w`), so at most 7
/// whole columns and one cut show.
const PANE_COL0: u8 = 3;
const COL_SLOTS: usize = 8;
const _: () = assert!(COL_SLOTS * 160 > 1152 && PANE_COL0 as usize + COL_SLOTS <= u8::MAX as usize);

/// One step of `d` rows on a row offset whose largest value is `max` — wm's model in row units (`line` 1).
fn rows_step(cur: usize, max: usize, d: isize) -> usize {
    wm::ScrollView { offset: cur.min(max), extent: max + 1, viewport: (0, 0, 1, 1), line: 1 }.step(d).off
}

/// The rows (view-relative) whose selection ink a pull changed and the strip `[r0, r1)` did not repaint.
fn sel_rows(old: usize, new: usize, top: usize, vis: usize, r0: usize, r1: usize) -> impl Iterator<Item = usize> {
    let moved = old != new;
    [old, new].into_iter().filter(move |&i| moved && i >= top && i < top + vis).map(move |i| i - top).filter(move |&r| r < r0 || r >= r1)
}

/// The strip rows `[r0, r1)` of a step, in `line` units from the viewport top.
fn strip_rows(st: &wm::ScrollStep, line: usize) -> (usize, usize) {
    let y0 = st.viewport.1;
    ((st.strip.0 - y0) / line, (st.strip.1 - y0).div_ceil(line))
}

// ── the tree ──

/// Tree rows `[r0, r1)` of the viewport exactly as the full paint draws them: the ground left of the gutter, the
/// selection or hover wash, the disclosure marker and the name. The one tree row painter. Returns the pixels painted.
fn tree_rows_paint(m: &Model, px: &mut [u32], r0: usize, r1: usize) -> usize {
    let g = &m.geom;
    let (row_h, mark_w) = (g.row_h(), g.mark_w());
    let ti = g.tree_pane().inner();
    let tvis = m.tree_visible();
    let (r0, r1) = (r0.min(tvis), r1.min(tvis));
    if r0 >= r1 || row_h == 0 {
        return 0;
    }
    let tsb = if m.tree.len() > tvis { SBW() } else { 0 };
    let w = ti.w.saturating_sub(tsb);
    fill(px, g, ti.x, ti.y + r0 * row_h, w, (r1 - r0) * row_h, theme::surface_content());
    for r in r0..r1 {
        let i = m.tree_scroll + r;
        if i >= m.tree.len() {
            break;
        }
        let row = &m.tree[i];
        let y = ti.y + r * row_h;
        let sel = i == m.tree_sel;
        if sel {
            let c = if m.focus == Pane::Tree { theme::accent() } else { theme::line_strong() };
            fill(px, g, ti.x, y, w, row_h, c);
        } else if m.hover == Hover::Tree(i) {
            hover_wash(px, g, ti.x, y, w, row_h); // QUARRYHOVER (B647): the kit's hover wash under the pointer
        }
        let ink = if sel && m.focus == Pane::Tree { theme::surface_window() } else { theme::text_primary() };
        let indent = PAD() + row.depth * mark_w;
        // Both triangle forms have their centre at `y + 4 * ts` by construction (column/row `i` spans
        // `i ..= i + 2*(n-i)`, whose midpoint is `n`, independent of `i`), so this offset puts the marker's centre
        // exactly on the row's.
        disclosure(px, g, ti.x + indent, y + row_h / 2 - 4 * g.ts, row.expanded, ink);
        text(px, g, ti.x + indent + mark_w + g.ts, y + g.ts, row.name.as_bytes(), ti.x + w, ink);
    }
    (r1 - r0) * row_h * w
}

/// The tree's model: viewport = its rows left of the `SBW()` gutter, line = the row pitch. `None` = it fits.
fn tree_view(m: &Model) -> Option<(wm::ScrollView, usize)> {
    let g = m.geom;
    let (rh, tvis, len) = (g.row_h(), m.tree_visible(), m.tree.len());
    if rh == 0 || tvis == 0 || len <= tvis {
        return None;
    }
    let ti = g.tree_pane().inner();
    let vp = (ti.x, ti.y, ti.w.saturating_sub(SBW()), tvis * rh);
    Some((wm::ScrollView { offset: m.tree_scroll * rh, extent: len * rh, viewport: vp, line: rh }, SBW()))
}

/// The tree's offset (rows) applied, the selection pulled inside the viewport (`max` then `min`, never `clamp`).
fn tree_pull(m: &mut Model, next: usize) {
    let vis = m.tree_visible();
    m.tree_scroll = next;
    m.tree_sel = m.tree_sel.max(next).min((next + vis).saturating_sub(1));
    m.settle();
}

fn tree_step_core(m: &mut Model, px: &mut [u32], st: &wm::ScrollStep) -> usize {
    let rh = m.geom.row_h().max(1);
    let old = m.tree_sel;
    tree_pull(m, st.off / rh);
    if st.moved == 0 {
        return 0;
    }
    let _ = wm::scroll_blit(px, m.geom.w, st);
    let (r0, r1) = strip_rows(st, rh);
    let mut n = tree_rows_paint(m, px, r0, r1);
    for r in sel_rows(old, m.tree_sel, m.tree_scroll, m.tree_visible(), r0, r1) {
        n += tree_rows_paint(m, px, r, r + 1);
    }
    n
}

fn tree_strip_ok(m: &Model, st: &wm::ScrollStep) -> bool {
    m.tree_scroll * m.geom.row_h() == st.was && tree_view(m).is_some_and(|(v, _)| v.viewport == st.viewport) && overlay_free(m)
}

/// The tree's `wm::ScrollFn`.
fn tree_scrolled(id: wm::WinId, st: &wm::ScrollStep) -> usize {
    pane_step(id, PANE_TREE, st, tree_strip_ok, tree_step_core, |m, st| tree_pull(m, st.off / m.geom.row_h().max(1)))
}

// ── the Icons grid ──

/// The grid's model whatever the view (the probe's): viewport = the whole grid rows left of the gutter, line = the
/// cell height, offset = the first row shown x the cell height. `None` = it fits, or an error is shown.
fn grid_geom(m: &Model) -> Option<(wm::ScrollView, usize)> {
    let g = m.geom;
    let li = g.list_pane().inner();
    let (_, ch) = iconview::cell(&g);
    let (cols, vis) = iconview::grid(&g, li);
    let len = m.list.len();
    let rows = len.div_ceil(cols.max(1));
    if m.err.is_some() || ch == 0 || rows <= vis {
        return None;
    }
    let top = iconview::top_row(len, m.list_scroll, cols, vis);
    let vp = (li.x, li.y, li.w.saturating_sub(SBW()), vis * ch);
    Some((wm::ScrollView { offset: top * ch, extent: rows * ch, viewport: vp, line: ch }, SBW()))
}

fn grid_view(m: &Model) -> Option<(wm::ScrollView, usize)> {
    if toolbar::view() != toolbar::View::Icons {
        return None;
    }
    grid_geom(m)
}

/// The grid's first row applied (`list_scroll` = its first item), the selection pulled into the visible rows.
fn grid_pull(m: &mut Model, row: usize) {
    let (cols, vis) = iconview::grid(&m.geom, m.geom.list_pane().inner());
    let cols = cols.max(1);
    let len = m.list.len();
    m.list_scroll = row * cols;
    let hi = ((row + vis) * cols).saturating_sub(1).min(len.saturating_sub(1));
    m.list_sel = m.list_sel.max(row * cols).min(hi);
}

fn grid_step_core(m: &mut Model, px: &mut [u32], st: &wm::ScrollStep) -> usize {
    let ch = iconview::cell(&m.geom).1.max(1);
    let li = m.geom.list_pane().inner();
    let (cols, vis) = iconview::grid(&m.geom, li);
    let cols = cols.max(1);
    let old = m.list_sel / cols;
    grid_pull(m, st.off / ch);
    if st.moved == 0 {
        return 0;
    }
    let _ = wm::scroll_blit(px, m.geom.w, st);
    let (r0, r1) = strip_rows(st, ch);
    let vw = st.viewport.2;
    let top = m.list_scroll / cols;
    let mut rows = r1.min(vis).saturating_sub(r0);
    let _ = iconview::rows_paint(m, px, li, r0, r1);
    for r in sel_rows(old, m.list_sel / cols, top, vis, r0, r1) {
        let _ = iconview::rows_paint(m, px, li, r, r + 1);
        rows += 1;
    }
    rows * ch * vw
}

fn grid_strip_ok(m: &Model, st: &wm::ScrollStep) -> bool {
    grid_view(m).is_some_and(|(v, _)| v.viewport == st.viewport && v.offset == st.was) && overlay_free(m)
}

/// The Icons grid's `wm::ScrollFn`.
fn grid_scrolled(id: wm::WinId, st: &wm::ScrollStep) -> usize {
    pane_step(id, PANE_CONTENT, st, grid_strip_ok, grid_step_core, |m, st| {
        let ch = iconview::cell(&m.geom).1.max(1);
        grid_pull(m, st.off / ch)
    })
}

// ── the Columns focus pane ──

fn cols_view(m: &Model) -> Option<(wm::ScrollView, usize)> {
    if toolbar::view() != toolbar::View::Columns {
        return None;
    }
    millercols::focus_view(m)
}

fn cols_step_core(m: &mut Model, px: &mut [u32], st: &wm::ScrollStep) -> usize {
    let rh = m.geom.row_h().max(1);
    let old = m.list_sel;
    list_pull(m, st.off / rh);
    if st.moved == 0 {
        return 0;
    }
    let _ = wm::scroll_blit(px, m.geom.w, st);
    let (r0, r1) = strip_rows(st, rh);
    let mut n = millercols::focus_rows_paint(m, px, r0, r1);
    for r in sel_rows(old, m.list_sel, m.list_scroll, m.list_visible(), r0, r1) {
        n += millercols::focus_rows_paint(m, px, r, r + 1);
    }
    n
}

fn cols_strip_ok(m: &Model, st: &wm::ScrollStep) -> bool {
    cols_view(m).is_some_and(|(v, _)| v.viewport == st.viewport && v.offset == st.was) && overlay_free(m)
}

/// The Columns focus pane's `wm::ScrollFn`.
fn cols_scrolled(id: wm::WinId, st: &wm::ScrollStep) -> usize {
    pane_step(id, PANE_CONTENT, st, cols_strip_ok, cols_step_core, |m, st| list_pull(m, st.off / m.geom.row_h().max(1)))
}

// ── `tests scrollview`'s pane legs ──

/// An offscreen model at 1024x768 with `n` list entries (`dirs`: folders, so the Icons glyphs read no resource),
/// `n` tree rows, in `cwd`.
fn probe_model(n: usize, dirs: bool, cwd: &str) -> Option<Model> {
    let sz = crate::video::metrics::size;
    let g = geometry(sz(1024), sz(768))?;
    let kind = if dirs { NodeKind::Dir } else { NodeKind::File };
    Some(Model {
        geom: g,
        hover: Hover::None,
        tree: (0..n).map(|k| TreeRow { path: alloc::format!("/t/{:04}", k), name: alloc::format!("TREE{:04}", k), depth: k % 4, expanded: k % 3 == 0 }).collect(),
        tree_sel: 1,
        tree_scroll: 0,
        cwd: String::from(cwd),
        list: (0..n as u64).map(|k| DirEnt { name: alloc::format!("ROW{:04}.TXT", k), kind, size: k * 37, mtime: None }).collect(),
        list_truncated: false,
        list_sel: 1,
        list_scroll: 0,
        focus: Pane::List,
        err: None,
        mounts: Vec::new(),
        cache: Vec::new(),
        cache_gen: 0,
        reads: 0,
        hits: 0,
        read_cycles: 0,
        click_ms: 0,
        click_row: 0,
        click_pane: Pane::List,
        status: None,
    })
}

/// A fixed walk (down 3, down 7, up 5, past a viewport, both clamps, up 3 lines) through a pane's live step body,
/// the viewport compared pixel for pixel with the pane's full row paint after every step. `Ok(steps)`.
fn pane_walk(
    m: &mut Model,
    v: Option<(wm::ScrollView, usize)>,
    mut core: impl FnMut(&mut Model, &mut [u32], &wm::ScrollStep) -> usize,
    mut full: impl FnMut(&mut Model, &mut [u32]),
) -> Result<usize, &'static str> {
    let (mut view, _) = v.ok_or("the pane did not overflow")?;
    let g = m.geom;
    let (vx, vy, vw, vh) = view.viewport;
    let line = view.line.max(1);
    let vis = vh / line;
    if vis < 2 {
        return Err("viewport too short for the leg");
    }
    let mut a: Vec<u32> = Vec::new();
    let mut b: Vec<u32> = Vec::new();
    if a.try_reserve_exact(g.w * g.h).is_err() || b.try_reserve_exact(g.w * g.h).is_err() {
        return Err("oom");
    }
    a.resize(g.w * g.h, 0);
    b.resize(g.w * g.h, 0);
    full(m, &mut a);
    let walk: [isize; 7] = [3, 7, -5, vis as isize + 2, -1000, 1000, -3];
    for &d in walk.iter() {
        let st = view.step(d * line as isize);
        view.offset = st.off;
        let painted = core(m, &mut a, &st);
        if st.blit_px > 0 && painted > (st.strip.1 - st.strip.0 + 2 * line) * vw {
            return Err("a step painted more than its strip and the two selection rows");
        }
        b.iter_mut().for_each(|p| *p = 0);
        full(m, &mut b);
        for y in vy..vy + vh {
            let o = y * g.w;
            if a[o + vx..o + vx + vw] != b[o + vx..o + vx + vw] {
                serial_println!("[scrollview] pane step d={} off={} row y={} differs from the full paint", d, st.off, y);
                return Err("the blitted pane differs from a full paint");
            }
        }
    }
    Ok(walk.len())
}

/// `tests scrollview`'s SCROLLPANES legs: `(tree, icons, columns, overlay, sidebar, cols)` (SIDEBARWHEEL B792: the sidebar
/// walked through `sidebar::step_in` over 60 synthetic rows, never the live ones; MILLERWHEEL B798: `cols`, every
/// non-focus column of a synthetic Columns plan walked through `millercols::col_step_in`, [`cols_probe`]). The tree, the Icons grid and the Columns
/// focus pane walked through their live step bodies against a full paint; the overlay gate: a clean model blits, the
/// context menu up or a mark on the folder does not (each raised and put back; nothing painted).
pub fn scrollpanes_probe() -> [Result<usize, &'static str>; 6] {
    let tree = match probe_model(200, false, "/scrollpanes") {
        Some(mut m) => {
            let v = tree_view(&m);
            pane_walk(&mut m, v, tree_step_core, |m, px| {
                let _ = tree_rows_paint(m, px, 0, m.tree_visible());
            })
        }
        None => Err("geometry declined 1024x768"),
    };
    let icons = match probe_model(400, true, "/scrollpanes") {
        Some(mut m) => {
            let v = grid_geom(&m);
            pane_walk(&mut m, v, grid_step_core, |m, px| {
                let li = m.geom.list_pane().inner();
                let _ = iconview::rows_paint(m, px, li, 0, iconview::grid(&m.geom, li).1);
            })
        }
        None => Err("geometry declined 1024x768"),
    };
    let columns = match probe_model(200, false, "/") {
        Some(mut m) => {
            let _paint = columns::PaintMark::new(); // the plan reads listings from the cache only
            let v = millercols::focus_view(&m);
            pane_walk(&mut m, v, cols_step_core, |m, px| {
                let _ = millercols::focus_rows_paint(m, px, 0, m.list_visible());
            })
        }
        None => Err("geometry declined 1024x768"),
    };
    let overlay = match probe_model(4, false, "/scrollpanes") {
        Some(m) => {
            let clean = overlay_free(&m);
            let menu = ops::menu_probe(|| overlay_free(&m));
            let marks = dragdrop::marks_probe(&m.cwd, "ROW0001.TXT", || overlay_free(&m));
            if clean && !menu && !marks { Ok(3) } else if !clean { Err("an overlay is up on the clean model") } else { Err("the menu or the marks did not stop the blit") }
        }
        None => Err("geometry declined 1024x768"),
    };
    let sidebar = match probe_model(4, false, "/s/0003") {
        Some(mut m) => {
            let rows: Vec<sidebar::Ent> = (0..60usize)
                .map(|k| sidebar::Ent {
                    label: alloc::format!("SIDE{:04}", k),
                    path: if k % 10 == 0 { String::new() } else { alloc::format!("/s/{:04}", k) },
                    removable: k % 7 == 0,
                    present: k % 5 != 0,
                })
                .collect();
            let v = sidebar::view_for(&m.geom, rows.len(), 0);
            let top = core::cell::Cell::new(0usize);
            pane_walk(
                &mut m,
                v,
                |m, px, st| {
                    let (t, n) = sidebar::step_in(m, px, &rows, st);
                    top.set(t);
                    n
                },
                |m, px| {
                    let _ = sidebar::rows_paint_in(m, px, &rows, top.get(), 0, usize::MAX);
                },
            )
        }
        None => Err("geometry declined 1024x768"),
    };
    [tree, icons, columns, overlay, sidebar, cols_probe()]
}

// ── SIDEBARWHEEL (rmbp-ledger B792) — the sidebar's step on the one model ──

/// Can the sidebar's band be blitted? (The model is the picture the step started from, and nothing is over it.)
fn side_strip_ok(m: &Model, st: &wm::ScrollStep) -> bool {
    sidebar::view(&m.geom).is_some_and(|(v, _)| v.viewport == st.viewport && v.offset == st.was) && overlay_free(m)
}

/// The sidebar's `wm::ScrollFn`: [`pane_step`] keyed, its strip body `sidebar::step`.
fn side_scrolled(id: wm::WinId, st: &wm::ScrollStep) -> usize {
    pane_step(id, PANE_SIDEBAR, st, side_strip_ok, |m, px, st| sidebar::step(m, px, st), |m, st| sidebar::set_scroll(st.off / m.geom.row_h().max(1)))
}

// ── MILLERWHEEL (rmbp-ledger B798) — every Columns column a pane on the one model ──
// The slot rides the ScrollFn as a const generic (wm's `ScrollFn` carries no pane): one body, [`COL_FNS`] the id
// scheme written down. Each is [`pane_step`] keyed, its strip body `millercols::col_step`.

/// Can on-glass slot `S`'s band be blitted? (The view is Columns, its model is the picture the step started from, and
/// nothing is over it.)
fn col_strip_ok<const S: u8>(m: &Model, st: &wm::ScrollStep) -> bool {
    toolbar::view() == toolbar::View::Columns
        && millercols::col_view(m, S as usize).is_some_and(|(v, _)| v.viewport == st.viewport && v.offset == st.was)
        && overlay_free(m)
}

fn col_step_core<const S: u8>(m: &mut Model, px: &mut [u32], st: &wm::ScrollStep) -> usize {
    millercols::col_step(m, px, S as usize, st)
}

fn col_pull<const S: u8>(m: &mut Model, st: &wm::ScrollStep) {
    millercols::col_set_top(m, S as usize, st.off / m.geom.row_h().max(1));
}

/// On-glass Columns slot `S`'s `wm::ScrollFn`.
fn col_scrolled<const S: u8>(id: wm::WinId, st: &wm::ScrollStep) -> usize {
    pane_step(id, PANE_COL0 + S, st, col_strip_ok::<S>, col_step_core::<S>, col_pull::<S>)
}

/// Slot `s`'s ScrollFn (pane `PANE_COL0 + s`).
const COL_FNS: [wm::ScrollFn; COL_SLOTS] =
    [col_scrolled::<0>, col_scrolled::<1>, col_scrolled::<2>, col_scrolled::<3>, col_scrolled::<4>, col_scrolled::<5>, col_scrolled::<6>, col_scrolled::<7>];

/// `tests scrollview`'s `cols` leg: a synthetic plan `[Up 200 rows sel 5, Up 120 rows sel 90, Focus 4 rows, Next 200
/// rows]` laid in the list pane of a 1920x1200 panel's geometry; the focus column (it fits) has no model, the three
/// others each have one with its own viewport, and each is walked through `millercols::col_step_in` against
/// `millercols::probe_rows_paint` ([`pane_walk`]). Never touches the live model, the listing cache or the column
/// offsets. `Ok(steps)` = the sum over the columns.
fn cols_probe() -> Result<usize, &'static str> {
    use millercols::{Col, Kind};
    let sz = crate::video::metrics::size;
    let mut m = probe_model(4, false, "/a/b").ok_or("geometry declined 1024x768")?;
    m.geom = geometry(sz(1920), sz(1200)).ok_or("geometry declined 1920x1200")?;
    let rows = |n: usize, tag: &str| -> Vec<(String, bool)> { (0..n).map(|k| (alloc::format!("{}{:04}", tag, k), k % 3 == 0)).collect() };
    let cols = [
        Col { kind: Kind::Up, path: String::from("/"), rows: rows(200, "ROOT"), sel: Some(5) },
        Col { kind: Kind::Up, path: String::from("/a"), rows: rows(120, "A"), sel: Some(90) },
        Col { kind: Kind::Focus, path: String::from("/a/b"), rows: rows(4, "B"), sel: Some(1) },
        Col { kind: Kind::Next, path: String::from("/a/b/B0000"), rows: rows(200, "N"), sel: None },
    ];
    let views = millercols::probe_views(&m, &cols);
    if views[2].is_some() {
        return Err("the focus column took a column slot model");
    }
    let xs: Vec<usize> = views.iter().flatten().map(|(_, v)| v.viewport.0).collect();
    if xs.len() != 3 || xs.windows(2).any(|w| w[0] >= w[1]) {
        return Err("a column is off the glass or two columns share a viewport");
    }
    let mut steps = 0usize;
    for (i, c) in cols.iter().enumerate() {
        let Some((r, v)) = views[i] else { continue };
        let line = v.line.max(1);
        let top = core::cell::Cell::new(v.offset / line);
        steps += pane_walk(
            &mut m,
            Some((v, SBW())),
            |m, px, st| {
                top.set(st.off / line);
                millercols::col_step_in(m, px, c, r, st)
            },
            |m, px| {
                let _ = millercols::probe_rows_paint(m, px, c, r, top.get());
            },
        )?;
    }
    Ok(steps)
}

// ── WMCLOSEHOOK (rmbp-ledger B1038, BP-video-18 kept) — FILE-TAIL. Quarry is told when its row is closed behind its
// back (the furniture disc, `wm::close_all_furniture` at a Log Out): `wm::close`'s WINID teardown clears `WIN` and then,
// after the drain with no wm lock held, runs [`close_hook`], which frees what [`close`] frees — ONE fn, [`closed_free`]
// (B1033's two statements, moved, not copied). The QUITLEAK seal and `CLOSES` are NOT touched by the hook: they are what
// convict a bypassed `Quit`.

/// The model and the surface's capacity: what a close frees, on either door.
fn closed_free() {
    *MODEL.lock() = None;
    *SURF.lock() = Vec::new();
}

/// wm's close hook (`wm::winid_register_close_hook`): free only the buffer the closed row seated, and only while no
/// reopen has published a new `WIN` (Quarry reuses its buffer; HOOK-OPEN-INFLIGHT is owed).
fn close_hook(_id: wm::WinId, surf: usize) {
    let seated = WIN.load(Ordering::Acquire) == wm::WIN_NONE && SURF.lock().as_ptr() as usize == surf;
    if seated {
        closed_free();
    }
}

/// `tests glassauth`: the names the list pane shows for `path`, through the ONE collector.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub(crate) fn glasswit_collect(path: &str) -> Result<Vec<String>, String> {
    collect(path).map(|(_, rows)| rows.into_iter().map(|r| r.name).collect())
}

/// `tests glassauth`: what drew `path` in Quick Look (`refused`: its name and why, no byte of it).
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub(crate) fn glasswit_ql(path: &str) -> &'static str {
    let mut px = alloc::vec![0u32; 320 * 200];
    quicklook::render_into(path, &mut px, 320, 200, false).0
}
