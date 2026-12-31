# VUGF2 — DESIGN: user-vug links vugface_core and becomes the UnaOS-native CAD app (task F2)

**ROUND 3 CONDITIONS.** Round 3 measured PASS with eight conditions. The section `ROUND 3 CONDITIONS (measurer +
seat)` at the end rewrites K1, K2, the una-abi block and the kernel line count; text it replaces is marked `[R3c]`. It
ends with `BUILD SPLIT`.

**ROUND 3 (after MEASURE: FAIL on round 2).** Round 2 is kept; its superseded text is marked `[R3]` and the section
`ROUND 3` at the end holds. In particular the ring-3 save protocol of §R2.1 is WITHDRAWN: the save is one kernel
operation (§R3.1).

**ROUND 2 (after MEASURE: FAIL on round 1).** Round 1 is kept below. Wrong facts are corrected in place and marked
`[R2]`. The section `ROUND 2` at the end SUPERSEDES round 1 on: the save road, the arroyo recipes, the memory model and
budget, aarch64 (compile-only, staged on no image), C2's effect, what moves into the core (C1), the idle wake, Save /
close, the build-std and profile lines, the selftest, the file type and the seat's behaviour decisions. Where round 1
and round 2 disagree, round 2 holds.

Read at `4a64b98b8` (branch `exec-vugf2`, the CAD line). Every `path:line` below is at that sha unless it says otherwise.
A design only: no code, no build, no QEMU was run for it. Figures marked "estimate" are derived from struct sizes and
recorded measurements, not measured for this design.

```
ALIGN
handler   Vug (CODEX §2, 3D). Charter: Vug — shared-core (vugface_core) + its UnaOS face (user-vug).
seam      the ring-3 face of R108: surface out (SYS_WIN_CREATE/PRESENT), input in (SYS_INPUT_POLL/WAIT -> view::Input),
          resize (INPUT_EV_WIN_RESIZE -> Input::Resize). The face is `View<()>` (unaos/libs/cad/vugface_core/src/view.rs:593
          `impl Face for ()`), the row LEDGER SR1327 named "the UnaOS face". No behaviour of Vug is written in user-vug.
extended (by name)
  vugface_core::view::View::input            unaos/libs/cad/vugface_core/src/view.rs:634   (called as is: THE order)
  vugface_core::raster::render / Frame        unaos/libs/cad/vugface_core/src/raster.rs:111 / :33 (THE software raster)
  vugface_core::raster::text                  unaos/libs/cad/vugface_core/src/raster.rs:427 (THE bitmap font; refusal strip)
  vugface_core::journal::Journal::{load, save_text, mark_saved, dirty}  journal.rs:868 / :1716 / :861 / :853
  vessels/vug-view Viewer::open_doc + GROUND_MM  vessels/vug-view/src/lib.rs:223-236 / :204 [R2: was :205]  -> MOVED into vugface_core (C1)
  vessels/vug-view Viewer::key save predicate    vessels/vug-view/src/lib.rs:144-145        -> MOVED into vugface_core (C1)
  vein_ring3::heap::Heap (#[global_allocator]) unaos/libs/sys/vein_ring3/src/heap.rs:63; MAX_SHIFT heap.rs:23 extended (C2)
  vein_ring3::files::{probe, read, append}    unaos/libs/sys/vein_ring3/src/files.rs:66 / :122 / :183
  vein_ring3::bus::keep + una_abi::mbox_recv  unaos/libs/sys/vein_ring3/src/bus.rs:24; unaos/crates/una-abi/src/lib.rs:3518
  vein_ring3::sys::{sys, write, now_ms}       unaos/libs/sys/vein_ring3/src/sys.rs:37 / :46 / :51
  una_abi::{args, input_ev_type/payload/xy/char, AppNote}  una-abi lib.rs:1471 / :461 / :466 / :472 / :3074 / :1261
  APPRES una_res_stamp (res/app.res doctypes) unaos/arroyo:4447
  arroyo build_user_xwin_aarch64 / user_elf_window_check  unaos/arroyo:4655 / :3809
  shell `run <path> <args>` (generic spawner)  unaos/crates/kernel/src/shell.rs:5490 -> :6604 (argv = [path, rest..])
  scripts/qmp_type.py typist (generic driver)  unaos/arroyo:5857 x86_install_typist is the pattern
not duplicated
  no rasteriser, no font, no key table (help::SHORTCUTS help.rs:14), no allocator, no file module, no syscall
  stub copy (vein_ring3::sys), no bus keep, no document writer (Journal::save_text), no open sequence and no save
  predicate in user-vug (both moved into the core first, C1). The crystal demo's code (main.rs) is not touched.
aarch64   [R2] COMPILE-ONLY. VUGCAD is staged on NO aarch64 image until the kernel's per-program memory rule lands;
          every aarch64 runtime sentence below is what the kernel code would answer, not something that runs.
kernel    ZERO kernel lines. Every ring-3 service F2 uses is served at 4a64b98b8 (section 2); the services with no
          server are NAMED (section 2.9) and F2 lives inside them, never around them.
BP-ids    keeps  BP-vug-1, -2, -4, -6; BP-ring3-1, -6, -9, -10, -11, -13, -15, -18, -19; BP-handlers-4; BP-shape-2;
                 BP-input-6, -9; BP-video-7.  BP-vug-3, -5, -7 untouched (no Make, scan or Vein road in F2).
          changes none.  new none (vug.md VUG-FACE-1 row gains an F2 clause; ring3.md §4 gains a VUGCAD table row).
```

## 1. user-vug today, and what changes

At `4a64b98b8`: `unaos/crates/user-vug/src/main.rs` is 4,108 lines, one bin, `#![no_std] #![no_main]`, no `alloc`.
It draws the quartz crystal demo (main.rs:1-277): a 288 x 288 ARGB8888 window (`SW`/`SH` main.rs:1118-1119,
SYS_WIN_CREATE main.rs:3207), 14 vertices rotated and projected in Q16.16 integer maths (no float), wireframe or
faceted shards with an adaptive detail ladder, rasterised in three bands by the parent and two SYS_THREAD_SPAWN
workers under a FUTEX barrier, presented per frame; an fps / click / LOD HUD in its own 7-row digit font
(`GLYPHS` main.rs:2680). Allocator: none. Heap: none (the fixed 16 KiB window model; no SYS_SBRK). Cargo features
`pinlo`, `pinhi`, `kvug` (Cargo.toml:59-74 [R2: was 58-74]) make four images per arch: VUG / VUGC / VUGX / VUGK. Profile
`opt-level = "z"` is a REQUIREMENT there (Cargo.toml:27-41: the aarch64 `.text` cliff at 0x2000). Lock file:
`una-abi` and `user-vug` only (Cargo.lock, 14 lines, version 4). `.cargo/config.toml` builds `core` and
`compiler_builtins` only. Recorded image sizes: VUG-X86.ELF 12,640 B, VUG.ELF 12,568 B (the main checkout's
`unaos/target/`, dated Sep 10/11; not rebuilt for this design).

The crystal stays as VUG.ELF. Three kernel fixtures run `/apps/VUG.ELF` and assert the crystal's behaviour: x86
WINX-8 needs >= 3 presents within 5 s of a `bg` launch (`unaos/crates/kernel/src/arch/x86_64/syscall.rs:19344`,
`:19403-19410`); aarch64 `uvug_witness` (`arch/aarch64/syscall.rs:10898`) asserts the 300-frame checksum;
aarch64 BGRUN-ST (`arch/aarch64/syscall.rs:10555`, `:10704`) kills a running VUG. An event-driven CAD face
presents once and parks, so replacing VUG.ELF's content turns WINX-8 red and would need kernel test edits (R142).
The KVUG ruling recorded in Cargo.toml:61-63 also keeps the crystal content in VUG.ELF.

What changes (C3, C4): the crate gains a SECOND bin, the CAD face, built only with feature `cad`:

| item | change |
|---|---|
| `Cargo.toml` | `[[bin]] name = "vugcad" path = "src/cad/main.rs" required-features = ["cad"]`; `cad = ["dep:vugface_core", "dep:doc_core", "dep:vein_ring3"]`; the three as optional path deps with `default-features = false` (vein_ring3 without `tls`); `[profile.release.package."*"] opt-level = "s"` for the cores (the root package keeps `"z"`, so the crystal's cliff is untouched; una-abi is const-only and is the crystal's only dependency) [R2: WRONG: `"*"` also matches the build-std packages `core` and `compiler_builtins` that the crystal links, so its bytes could change; ROUND 2 §R2.8 names each package instead] |
| `Cargo.lock` | gains the closure of section 5 (20 path packages + `libm 0.2.16`, the root workspace's version) |
| `.cargo/config.toml` | `build-std = ["core", "compiler_builtins", "alloc"]` [R2: kept; the crystal links no `alloc`] (user-una's line). The crystal links no `alloc`; the guard is a byte compare of the four crystal images before and after (section 6) |
| `src/cad/main.rs` + modules | NEW: `_start`, window, ring decode -> `Input`, the loop, the ARGB blit, open / save over vein_ring3::files, the selftest, the panic-path refusal. Estimate 600-900 lines |
| `user-vugcad-x86.ld`, `user-vugcad.ld` | NEW: the ELF-window shape of `user-una-x86.ld` / `user-una.ld` (linked at `USER_XWIN_VA_X86`, no PHDRS, `.note.unaos.app` kept) |
| `res/app.res`, `res/icon.svg` | NEW: name, signature `org.unaos.vug`, kind windowed, doctypes (section 2.8); stamped only by the vugcad builds (`build_one_vug_*` never call `una_res_stamp`) |
| `src/main.rs` | unchanged |

The staged name of the CAD image is open (section 7, item 1); this document writes `VUGCAD.ELF`.

## 2. Every call into vugface_core, and every ring-3 service with its server

### 2.1 Calls into vugface_core (signatures at 4a64b98b8)

| call | signature | file:line | used for |
|---|---|---|---|
| `Model::from_triangles` | `pub fn from_triangles(positions: &[[f64; 3]], triangles: &[[u32; 3]]) -> Result<Model, String>` | model.rs:27 | the ground quad (until C1 moves it) |
| `Model::from_mesh` | `pub fn from_mesh(mesh: Mesh) -> Result<Model, String>` | model.rs:33 | opening an STL / OBJ / PLY |
| `model::mesh_from_bytes` | `pub fn mesh_from_bytes(path: &str, ext: &str, bytes: &[u8]) -> Result<Mesh, String>` | model.rs:99 | file bytes to a mesh |
| `View::new` | `pub fn new(model: &Model, size: (u32, u32), preset: Preset) -> View<X>` (X = `()`) | view.rs:208 | the face at the window size, `Preset::Una` (view.rs:73) |
| `View::input` | `pub fn input(&mut self, model: &Model, input: Input) -> bool` | view.rs:634 | every event; `true` = redraw |
| `Input` | `Press { button: Button, mods: u8, x: f64, y: f64 }`, `Release { x, y }`, `Move { x, y }`, `Wheel { dy: f64 }`, `Key(&'a str)`, `Resize { w: u32, h: u32 }` (`Pinch` unused: section 2.3) | view.rs:613-629 | the vocabulary |
| `Button::from_wire` | `pub fn from_wire(button: u8) -> Option<Button>` (0 left, 1 right, 2 middle) | view.rs:48 | HID bit index -> button |
| `View::home` | `pub fn home(&mut self, model: &Model)` | view.rs:311 | after open |
| `Design::shown` | `pub fn shown(&self) -> Option<Arc<Model>>` | sketch.rs:498 | home on the body |
| `raster::render` | `pub fn render<X: Face>(model: &Model, view: &View<X>) -> Frame` | raster.rs:111 | the frame |
| `raster::Frame` | `pub struct Frame { pub width: u32, pub height: u32, pub rgba: Vec<u8>, pub inv_z: Vec<f32>, pub id: Vec<u32> }` | raster.rs:33 | blit source; the refusal strip (rgba only) |
| `raster::text`, `raster::rgba`, `raster::BACKGROUND` | `pub fn text(fr: &mut Frame, s: &str, x: f32, y: f32, col: [u8; 4])`; `pub fn rgba(c: u32) -> [u8; 4]`; `pub const BACKGROUND: u32` | raster.rs:427 / :52 / :18 | refusal strip; selftest pixel count |
| `Journal::load` | `pub fn load(&mut self, doc: Doc) -> Result<Regen, String>`; `Regen { pub face, pub body, .. }` | journal.rs:868 / :195 | open a .vug (until C1) |
| `Journal::save_text` | `pub fn save_text(&mut self) -> String` (doc_core `upgrade` + `write`) | journal.rs:1716 | THE save text |
| `Journal::mark_saved` / `dirty` | `pub fn mark_saved(&mut self, text: String)` / `pub fn dirty(&self) -> bool` | journal.rs:861 / :853 | after a write; close request |
| `Journal::disk` | `pub disk: Option<Result<String, String>>` | journal.rs:341 | the save's corner line (painted by journal.rs:887) |
| `journal::busy` | `pub fn busy(d: &Design) -> bool` | journal.rs:847 | the save predicate (until C1) |
| `doc_core::read` | `pub fn read(text: &str) -> Result<Doc, Refusal>` | unaos/libs/cad/doc_core/src/lex.rs:271 | .vug text -> Doc (NoLib: a `lib=` part refuses by name) |

After C1 the app calls, instead of the host-shaped sequences above: `View::open_doc(&mut self, doc: Doc) ->
Result<Model, String>` [R2: a constructor instead, returning `(View, Model)`; and C1 moves far more: ROUND 2 §R2.6] (the body of vug-view lib.rs:223-236: the ground quad of `GROUND_MM`, `journal.load`, face and
body set, home on `shown()` else the ground; returns the ground model) and `journal::save_key(view: &View<X>, k: &str)
-> bool` (lib.rs:144-145: `"Meta+s"`, or `"s"` with `!busy(&design)` and no edge tool). vug-view calls both, so the
two faces read one definition. `WHEEL_DETENT_DY: f64` joins view.rs beside `Input::Wheel` (section 2.3).

### 2.2 Window surface and its size limit

| service | ring-3 call | server (x86 / aarch64) |
|---|---|---|
| create | `SYS_WIN_CREATE(w, h)` (29, una-abi lib.rs:233) | syscall.rs:2592 -> `sys_win_create` :3567 / syscall.rs:6888 -> :12398 |
| surface VA | window base + 0x5000; flags word at base + 0x4000 + 0x20 (user-vug main.rs:3197-3226; the ELF-window apps' `landmark_base`, user-una main.rs:948 / :952) | the RO info page |
| present | `SYS_WIN_PRESENT(win)` (30) / `SYS_WIN_PRESENT_ROWS(win, y0, y1)` (33) | syscall.rs:2593 / :2597 ; syscall.rs:6889 / :6894 |
| resize | `INPUT_EV_WIN_RESIZE` (9, una-abi lib.rs:757): content w x h, stride unchanged | `wm::resize_notify` unaos/crates/kernel/src/video/wm.rs:29862 (both arches) |
| close request | `INPUT_EV_CLOSE_REQ` (10, lib.rs:762); WM kills `CLOSE_REQ_BOUND_MS` = 3000 ms later (lib.rs:764) | x86 syscall.rs:30278, inside `app_quit_request`, `#[cfg(feature = "wc")]` (syscall.rs:30267-30268) [R2: x86 + wc ONLY; aarch64 and x86 without wc send none] |

Size limit: 288 x 288 on both arches: x86 `FB_WIN_MAX_W/H` unaos/crates/kernel/src/arch/x86_64/memory.rs:538-539
(checked at syscall.rs:3573), aarch64 `boot.rs:101-102` and `mmu_tegra_el0.rs:200-201`. A larger request is -EINVAL.
The cap is not published in una-abi; [R2: SIX apps, not five] mirror it as a literal: user-una main.rs:102-103,
user-midden :115-116, user-aether :112-113, user-lumen :183-184, user-stria :81-82, user-vug :1118-1119. F2 asks for the cap and takes the info page's geometry; the
mirror is open point 4. Pixel format: ARGB8888 little-endian (bytes B, G, R, A); `Frame::rgba` is straight RGBA,
so the blit swaps R and B per pixel into rows of stride `created_w * 4`. No shared RGBA->surface writer exists
(Aether and Stria each blit their own); the blit is the face's "surface out" and stays in the app.

### 2.3 Pointer and keys

Ring: `SYS_INPUT_POLL` (27) drains, `SYS_INPUT_WAIT` (28) parks; x86 syscall.rs:2610/:2611 -> `sys_input_poll`
:6148 / `sys_input_wait` :6072; aarch64 :6886/:6887 -> :14577 / :14647. Packing: `pack_input` x86 syscall.rs:5613,
aarch64 :13165.

| ring event | payload | -> `Input` |
|---|---|---|
| `INPUT_EV_MOUSE_ABS` (4) | window px, i16 x/y (`input_ev_xy`) | `Move { x, y }`; kept as the pointer for button edges |
| `INPUT_EV_MOUSE_REL` (3) | dx/dy | ignored (an ABS follows each REL: lib.rs:407-424) |
| `INPUT_EV_BUTTON` (5) | the CURRENT mask (bit 0 primary) | XOR against the last mask: a set bit `i` -> `Press { button: Button::from_wire(i), mods: 0, x, y }` (bit index = wire number: 0 left, 1 right, 2 middle); a cleared bit -> `Release { x, y }` |
| `INPUT_EV_WHEEL` (6) | i8 detent, + = away (`as u8 as i8`) | `Wheel { dy: -(d as f64) * WHEEL_DETENT_DY }` (the core zooms in on negative dy, view.rs:439-446) |
| `INPUT_EV_KEY_DOWN` (1) | byte | the f2-ring-keys.txt map (docs/dev/evidence/wave36-seat/vugfacecore/f2-ring-keys.txt): 0x20..=0x7E the one char (`h 0 1 3 7 p l c a e o d f F t u U ?` and typed values), 0x1B "Escape", 0x0A/0x0D "Return", 0x08 "BackSpace", 0x7F "Delete", 0x1D/0x1C "Left"/"Right", 0x1F/0x1E "Up"/"Down", [R2: and 0x8F/0x90 "Page_Up"/"Page_Down" (una-abi `KEY_PGUP`/`KEY_PGDN`; no Vug row reads them on `()`)]; 0x01..=0x1A dropped (no Vug Ctrl road) |
| `INPUT_EV_KEY_UP` (2) | byte | ignored (the face reads presses) |
| `INPUT_EV_CHAR` (13) | scalar | `Key(<the char>)` |
| `INPUT_EV_ACTION` (7) | discriminant (clipboard.rs:382) | 51 Undo -> "u", 52 Redo -> "U", 53 Help -> "?", 15 / 16 (Home / End on PC, TERMSEL2) -> "Home" / "End"; every other action dropped |
| `INPUT_EV_WIN_RESIZE` (9) | w, h | `Resize { w, h }` |
| `INPUT_EV_CLOSE_REQ` (10) | win | not an `Input`: the app's close road (open point 9) |

Modifiers reaching ring 3 today: none as state. Shift reaches only folded into the byte (`U`, `F`, `?`); Ctrl
reaches as a C0 byte for letters (drivers/xhci/mod.rs:230-241); Cmd and Alt type nothing (mod.rs:227-229) and reach
only as a resolved `INPUT_EV_ACTION`. The ring has no modifier field (una-abi lib.rs:398-400); Ctrl+digit, Ctrl+Tab, Ctrl+=/-, Ctrl+Return press their own bytes 0x80..=0x8E (lib.rs:501-518). What the face needs:
`MOD_SHIFT` / `MOD_CONTROL` / `MOD_ALT` on a press (view.rs:26-30): Una's pan is Shift+middle and zoom-drag
Ctrl+middle (the `Preset::Una` row of `Preset::table`, view.rs:88-100), Alt+Left is the middle button for a one-button pointer (`resolve`, view.rs:112-113); `Meta+s` and
`Meta+Shift+s` are the host's save chords. F2 passes `mods: 0`: with a three-button mouse, Una orbits (middle) and
zooms (wheel), `p` reaches Onshape (right orbit, middle pan); on the rMBP trackpad (one button) navigation is the
view keys `h 0 1 3 7` only. Pinch: the trackpad's gestures are the system's (BP-input-20); no pinch reaches ring 3,
so `Input::Pinch` is not mapped.

### 2.4 Text drawing

Served by the face itself: `raster::glyph` / `raster::text` (raster.rs:405 / :427), the 3x5 bitmap font every overlay
already uses (journal panel, corner line, help). F2 links no font_core. The refusal strip (section 4.4) uses the same
`raster::text` into a rgba-only `Frame`.

### 2.5 Clock

`vein_ring3::sys::now_ms` (sys.rs:51) over `SYS_GETINFO` (7): x86 syscall.rs:2588, aarch64 :6866; 1 ms ticks on x86,
4 ms on aarch64 (`GETINFO_TICK_HZ`, una-abi lib.rs:572-578). The face core takes no time (BP-vug-4; a click is
`CLICK_PX` of travel, view.rs:84). The app reads the clock only for the selftest and witness lines.

### 2.6 File read / write

`vein_ring3::files` (files.rs:1-240) is ring 3's file module: `probe` (:66: SYS_WHOAMI for the home, then
SYS_PATH_READ), `read` (:122, a loop of `SYS_PATH_READ` up to 32 KiB a call), `append` (:183: `PATH_W_TRUNC |
PATH_W_MKDIRS` on the first chunk when `create`, then chunks at offsets). Servers: x86 `SYS_PATH_READ/WRITE` are served
on EVERY x86 kernel (`selfdiag`: `sys_pathio` syscall.rs:30050; without it `sys_pathread` :30706 / `sys_pathwrite`
:30968, dispatch :2624); `SYS_WHOAMI` x86 :30103. aarch64 serves PATH_* only under `selfdiag` (dispatch syscall.rs:6874,
`sys_pathio` :26091), which the Pi and Tegra image legs carry (arroyo:8460-8461). Open: read the whole file (32 KiB
steps into a Vec until a short read), `doc_core::read`. Save: `Journal::save_text`, `files::append(.., create = true,
..)`, read back and compare, then `mark_saved`; the outcome is `Journal::disk` (the corner line).

The whole-file replace rule: `wholefile_core` is NOT on this line (it is on `exec-readside`, tip 0105c929a, last touched at 9a82921f7:
`unaos/libs/fs/wholefile_core/src/lib.rs`), and its own header there says replacing a whole file is not in it ("the
save rule ... failed review and was left out (the SAFE-SAVE plan, steps S2..S7)"). `SYS_RENAME` takes a root leaf only
(ring3.md §7). [R2: WRONG. `SYS_PATH_WRITE` + `PATH_W_RENAME` (una-abi lib.rs:2582-2606, `vfs::ring3_rename` vfs.rs:3775-3815)
renames any path on native UnaFS, both arches; and on a `selfdiag` kernel `PATH_W_TRUNC` is `put_file` = unlink, create,
write (selfdiag.rs:146-150, vfs.rs:4003-4011), not a truncate. ROUND 2 §R2.1 is the save.] So a ring-3 save today is truncate-then-write: a failure mid-write leaves a short file. F2 does not
write its own replace rule (it belongs in wholefile_core, owed SAFE-SAVE); the read-back compare names a short write
on the corner line. Open point 5.

### 2.7 Open from the system

argv[1] (`una_abi::args`, lib.rs:1471; the args page is filled by every launcher, `run_user_image_argv`
x86 syscall.rs:16884) at start; a running instance receives `BUS_VERB_OPEN_ARG` (27, lib.rs:3181) under ONEINSTANCE
(BP-ring3-18) through `una_abi::mbox_recv` (lib.rs:3518) with `vein_ring3::bus::keep()` (bus.rs:24) (BP-ring3-19).
An absent argv[1] path is a new document targeted at that path (open point 7).

### 2.8 File type and opener registration

Opener: APPRES. `res/app.res` `doctypes = <mime>` stamped by `una_res_stamp` (arroyo:4447) into `.note.unaos.res`;
the registrar writes the program into `una:apps` of the type object (unaos/crates/kernel/src/fs/appres.rs:21-22,
`registrants` :713), and `assoc::opener_for_in` (fs/assoc.rs:90) opens with it. No kernel line.
Type: NO SERVER for `.vug`. `type_core::EXT_TABLE` (unaos/libs/sys/type_core/src/lib.rs:62-82) has no `vug` row, and
content beats the name (fs/filetype.rs:8-12): a .vug file is text and sniffs `text/plain`, so it opens in the text
editor. Owed: a MIME constant, a `sniff_magic` row for the header `vug-doc version=` (doc_core writes it), an
EXT_TABLE row, a `type_registry_core::TYPE_FACTS` row (lib.rs:32). These are shared-core lines the kernel links; C5
holds them separate (open point 6).

### 2.9 Services with NO server today

1. Modifier state on a press or a key (Shift / Ctrl / Alt / Cmd): the ring has no modifier field (una-abi lib.rs:398-400).
2. The Save and Save As chords: no `INPUT_EV_ACTION` code for Cmd+S / Cmd+Shift+S (`action_code` clipboard.rs:382-421 ends at 53 Help); `s` reaches as ASCII. No Save As path dialog either: DIALOG2 alerts carry buttons only (una-abi lib.rs:1834-1846).
3. Home / End as keys: they type nothing and arrive only as `INPUT_EV_ACTION` 15 / 16 (mapped in section 2.3; f2-ring-keys.txt names the byte owed, NLE-JUMP-ENDS-KERNEL-BYTES).
4. A window surface larger than 288 x 288 (memory.rs:538-539, boot.rs:101-102): a fixed cap, not derived from the panel or memory (R90).
5. A ring-3-readable heap ceiling: x86 arms `XWIN_CEIL[s]` = min(free kernel heap / 2, window) at launch (memory.rs:4730-4736) and a `SYS_SBRK` past it TERMINATES the asker (memory.rs:4375 -> `xwin_oom` :4747), with no way for ring 3 to read it.
6. A ring-3-readable free-memory figure on aarch64: heap frames come from the 48 MiB kernel heap (allocator.rs:42; xwin.rs:28-30) with no per-slot ceiling; `SYS_SBRK` answers -ENOMEM at exhaustion (xwin.rs:399-405, -ENOMEM at :405).
7. [R2: WRONG, there IS a server: `PATH_W_RENAME`, una-abi lib.rs:2582-2606; ROUND 2 §R2.1] Atomic whole-file replace (section 2.6).
8. The `.vug` file type (section 2.8).
9. A `lib=` machine library beside a part: the host's `doc_host::DirLib` is std; ring 3 has no `doc_core::Lib`, so `read` (NoLib, lex.rs:1334) refuses such a part by name.
10. Single allocations over 8 MiB: the ring-3 heap's largest class is 2^23 (heap.rs:23); a larger layout returns null. This one is a shared ring-3 core, not the kernel; C2 serves it.

## 3. Rendering

The face's output is a finished RGBA frame, not a display list: `raster::render` (raster.rs:111) runs the existing
software rasteriser over the shown model's f32 buffers (back-face cull, edge-function fill with a perspective 1/z
buffer, flat shading from palette_core colours, the ground grid, the axis triad), then `View::overlay` paints the
sketch, edge tool, journal panel, corner line and help in the bitmap font (view.rs:279-285). No new rasteriser: this
is the one both faces run (LEDGER SR1326-SR1327). The app's per-redraw path is:

1. drain the ring (bounded per pass, as user-vug's `MAX_DRAIN_PER_FRAME` [R2: superseded: no fixed 64, ROUND 2 §R2.7]), each event through `View::input`, OR the
   returned booleans; pointer moves coalesce for free (each is cheap; the render happens once);
2. if any returned true: `render` -> swap R/B into the surface rows `0..h` -> `SYS_WIN_PRESENT_ROWS(win, 0, h)` (or
   `SYS_WIN_PRESENT`); drop the Frame (its three blocks return to the size-class free lists and are reused next frame);
3. if nothing is pending: `SYS_INPUT_WAIT` (both arches serve it). One thread; no workers (the raster is one pass).

## 4. Memory

### 4.1 The ring-3 heap the app gets

The ELF window is 64 MiB on both arches (`USER_WINDOW_BYTES` = 67,108,864, una-abi lib.rs:1205): image span + heap +
guard + stack. The heap grows by `SYS_SBRK` (58) from the page after the highest segment (x86 memory.rs:4366, aarch64
xwin.rs:379). Window heap, with the image estimated at 4 MiB (section 5) and the 256 KiB stack the ELF-window builds
pass (`-z stack-size=0x40000`, arroyo:4509):

    H_win = 67,108,864 - 4,194,304 (image, estimate) - 262,144 (stack) - 4,096 (guard) = 62,648,320 B

The app computes H_win at run time without the kernel: window top (`USER_XWIN_VA` + `USER_WINDOW_BYTES`) minus its
stack and guard minus `SYS_SBRK(0)`.

x86: ceiling C = min(F / 2, H_win), F = free kernel heap at launch (memory.rs:4733), kernel heap 256 MiB
(allocator.rs:40). From recorded desktop heaps (KiB, flights, not this sha):

| record | heap used B | F B | F / 2 B | C B |
|---|---|---|---|---|
| flight 37 `heap_kb=96608` | 98,926,592 | 169,508,864 | 84,754,432 | 62,648,320 |
| flight 39 `heap_kb=114835` | 117,591,040 | 150,844,416 | 75,422,208 | 62,648,320 |
| flight 37 rebuild `heap_kb=139000` | 142,336,000 | 126,099,456 | 63,049,728 | 62,648,320 |

So on those desktops C = H_win (the window binds, by 401,408 B in the worst row). C falls below H_win when the kernel
heap in use passes 268,435,456 - 2 x 62,648,320 = 143,138,816 B (other ring-3 windows' frames count: they come from
the same heap).

aarch64: no ceiling; window frames and the launcher's read of the image both come from the 48 MiB kernel heap
(50,331,648 B, allocator.rs:42; xwin.rs:28-30; IMAGE_CAP = 12,582,912 B, xwin.rs:54). Available heap = free kernel
heap at launch minus the image twice (file read + segments) minus one 4 KiB L3 per 2 MiB touched. The free figure
at the Pi desktop is not recorded anywhere this design found: UNMEASURED (open point 3).

### 4.2 The face's measured peak, carried to the window size

Host measurement (`unaos/libs/cad/vugface_core/tests/heap.rs:96-106`, exact-size counting allocator, 800 x 600):
cube mesh 5,761,328 B, cube document 5,775,389 B, param plate 5,794,015 B, face-made pocket + one regenerate
5,854,165 B; ceiling pinned 7,340,032 B. The frame is 12 B a pixel (rgba 4 + 1/z 4 + id 4): 5,760,000 B at 800 x 600.
Non-frame part = peak - 5,760,000: 1,328 / 15,389 / 34,015 / 94,165 B.

At the UnaOS window, 288 x 288 = 82,944 px: frame = 995,328 B (each buffer 331,776 B).

| case | exact (frame + non-frame) | on vein_ring3's heap (upper) |
|---|---|---|
| cube mesh | 996,656 | |
| cube document | 1,010,717 | |
| param plate | 1,029,343 | |
| pocket + regenerate | 1,089,493 | 3 x 524,288 + 2 x 94,165 = 1,761,194 |

The heap rounds every block to a power of two (heap.rs:9-14): each 331,776 B buffer takes the 524,288 B class, and
the non-frame part is bounded by 2 x. Its peak is its footprint (memory is never handed back, heap.rs:11-12). The
non-frame figure is the 800 x 600 one carried unchanged (the overlay and projection buffers scale with the frame but
are small; estimate). The selftest prints the on-target peak from `HEAP.usage()` (heap.rs:104), which replaces this
estimate with a measurement on each arch.

### 4.3 Per-frame buffers and a real model

Per redraw: one `Frame`, 995,328 B exact / 1,572,864 B in classes, freed after the blit and reused. The surface is
kernel-mapped (not heap). A real model (estimate from struct sizes at 4a64b98b8, closed mesh, V = T / 2; Vec3 24 B,
`[u32; 3]` 12 B, `Aabb3` 48 B, BVH `Node` 56 B, `LEAF` 4, mesh_core bvh.rs:12-36, lib.rs:34-37, :306-317; model.rs:16-57):
retained per triangle 12 (positions) + 12 (triangles) + 6 (f32 positions) + 12 (indices) + 4 (BVH order) + <= 56
(BVH nodes) = about 102 B; transient at `Model::from_mesh` about 98 B more (vertex normals, BVH boxes and centroids);
a binary STL adds its 50 B/triangle file bytes and an unwelded soup (84 B/triangle) during `mesh_from_bytes`. Peak
about 300 B/triangle exact, <= 600 B/triangle in classes. At the x86 C above that opens about
(62,648,320 - 1,761,194) / 600 = 101,478 triangles. With MAX_SHIFT 23 a single Vec stops first: an STL file over
8 MiB (167,772 triangles) or a BVH node / box Vec over 8 MiB (149,796 triangles) is refused. Unmeasured; the heap.rs
suite has no real-model case (open point 3).

Two caps in the core cost heap without a caller limit: `UNDO_DEPTH` = 64 document snapshots (journal.rs:40), and the
replay / regenerate / boolean roads, which take no byte budget. Only `fea_core::Study::budget` (unaos/libs/cad/fea_core/src/study.rs:193,
default `usize::MAX` :225) and geom_core's sparse roads take the caller's bytes; vugface_core links neither road
today (its Cargo.toml has no fea_core), so F2 hands no budget in code.

### 4.4 The budget to report back, and what a refused allocation does

Study::budget (x86), for the day the face runs a study: fea_core counts exact bytes; the heap charges up to twice
that per block, so the budget is half of what is left after the face, minus a reserve R (64 KiB refusal reserve +
64 KiB `GROW_MIN` slack, heap.rs:27):

    budget_x86 = floor((C - face - R) / 2)
               = floor((62,648,320 - 1,761,194 - 131,072) / 2) = floor(60,756,054 / 2) = 30,378,027 B

[R2: this number is an EXAMPLE only, not the budget. The budget is the caller's argument computed from room at run
time, never a constant (ROUND 2 §R2.3); footprint is the program break, not `usage()`.]

with C = H_win (holds while the kernel heap in use is under 143,138,816 B), the image at its 4 MiB estimate, the
pocket at 288 x 288 as the face. The app computes the same formula at run time from H_win and `HEAP.usage()`.
Study::budget (aarch64) [R2: moot while compile-only] = floor((min(H_win, A) - face - R) / 2) with A the free kernel heap at launch: UNMEASURED,
and strictly below 50,331,648 - 2 x image; it must also leave the kernel its own heap (no ceiling protects it).

A refused allocation, per arch [R2: the aarch64 column is the kernel's answer read from code; VUGCAD does not run there]:

| where | aarch64 | x86 |
|---|---|---|
| a layout over the largest class | `class_of` gives None, null (heap.rs:78, :147) -> `handle_alloc_error` -> panic | same |
| `SYS_SBRK` past the window | -ENOMEM (xwin.rs:390-392) -> null (heap.rs:40) -> panic | -ENOMEM (memory.rs:4381-4384) -> null -> panic |
| kernel heap out of frames | -ENOMEM, pages unwound (xwin.rs:399-405) -> null -> panic | TERMINATED: `xwin_oom(.., "heap-frames")` (memory.rs:4399) |
| past the slot ceiling inside the window | no ceiling | TERMINATED: `xwin_oom(.., "ceiling")` (memory.rs:4375): `[task] oom slot= heap_kb= ceiling_kb= reason=ceiling`, toast `<name> stopped: oom:<kb>` (BP-ring3-15) |

The app's two layers:

1. [R2: superseded by §R2.3, against the BREAK, not `usage()`] Pre-flight (keeps the session): before an allocation whose size the app knows, it compares against
   `H_win - HEAP.usage().0` and refuses by name on the corner line (`Journal::disk = Some(Err(..))`), the document
   untouched: a resize (12 x w x h), a file read (its size), a save (the text's size).
2. The panic path (ends the session, named, no fault): no_std's default alloc error handler panics with
   "memory allocation of N bytes failed" [R2: 42 characters do not fit 288 / 8 = 36 glyphs, and the font has no
   lowercase but o, d, f; the strip text is ROUND 2 §R2.3's]; the app's `#[panic_handler]` (panic = abort) frees a 64 KiB block it took
   at start, builds a rgba-only `Frame` strip (288 x 12 x 4 = 13,824 B, the 16 KiB class), `raster::text`s the
   upper-cased message into it, blits it over the bottom rows, presents, writes
   `[vugcad] refused cause=oom bytes=<N> live=<B> peak=<B>` to serial, then parks on the ring until Esc or a close
   request and exits status 4. A second panic inside the handler exits 3 at once.

What F2 cannot make an in-app refusal: the x86 ceiling and heap-frames kills, while the ceiling is unreadable
(section 2.9 item 5). On the recorded desktops C = H_win, so the pre-flight against H_win keeps the app under the
ceiling for every allocation it can size; a core-internal allocation that crosses it is the kernel's named kill.

## 5. The ELF

Dependency closure the vugcad bin gains (from each Cargo.toml's `[dependencies]`, path deps followed, at
4a64b98b8; "src lines" is `wc` over `src/**.rs`, in-file test modules included):

| crate | no_std | unsafe | src lines | pulled by |
|---|---|---|---|---|
| unaos/libs/cad/vugface_core | `#![no_std]` | forbid | 5,871 | the app |
| unaos/libs/cad/doc_core | yes | forbid | 7,324 | vugface_core, the app |
| unaos/libs/cad/brep_core | yes | forbid | 7,574 | vugface_core, doc_core, scan_core |
| unaos/libs/cad/sketch_core | yes | forbid | 1,626 | vugface_core, brep_core, doc_core |
| unaos/libs/cad/mesh_core | yes | forbid | 1,958 | vugface_core, brep_core, scan_core |
| unaos/libs/cad/geom_core | yes | forbid | 3,680 | every cad core |
| unaos/libs/cad/make_core | yes | forbid | 4,434 | doc_core |
| unaos/libs/cad/scan_core | yes | forbid | 6,103 | make_core |
| unaos/libs/sys/palette_core | yes | forbid | 898 | vugface_core, scan_core |
| unaos/libs/fs/zip_core | yes | forbid | 423 | mesh_core (3MF) |
| unaos/libs/vcs/git_core | yes | forbid | 8,916 | zip_core (default-features off) |
| unaos/libs/sys/crypto_core | yes | not forbidden | 8,706 | git_core |
| unaos/libs/media/pixel_core | yes | forbid | 6,464 | zip_core, git_core |
| unaos/libs/media/vp8_core | yes | forbid | 2,779 | pixel_core |
| unaos/libs/media/raw_core | yes | forbid | 3,072 | pixel_core |
| unaos/libs/media/yuv_core | yes | forbid | 1,202 | pixel_core, vp8_core, probe_core |
| unaos/libs/media/svg_core | yes | forbid | 9,728 | mesh_core |
| unaos/libs/text/font_core | yes | forbid | 33,327 | svg_core |
| unaos/libs/media/probe_core | yes | forbid | 1,429 | scan_core |
| unaos/libs/sys/vein_ring3 (no `tls`) | yes | stubs and heap | 2,099 (all modules) | the app |
| unaos/crates/una-abi | yes | const-only | | the app (already) |
| libm 0.2.16 (crates.io) | yes | | | geom_core and others |

20 path crates (una-abi already linked) + libm. Every one is `#![no_std]`; the host workspace compiles each with
`default-features = false` today (root Cargo.toml members). x86 ring-3 float is hardware SSE2 with a per-task FXSAVE
(BP-ring3-11, `x86_64-unknown-none.json:15`); aarch64 is `+neon` (aarch64-base.json:7) with EL0 q-registers saved at
exceptions.rs:215-238.

Size: unmeasured. Recorded stripped ring-3 ELFs: LUMEN-X86 326,152 B, STRIA 1,023,224 B (x86), AETHER 3,073,064 B
(x86, db2a0fde). LTO drops what the face never calls (3MF, SVG and font paths in mesh_core; the scan fusion). Estimate
1-4 MiB. Caps: x86 `user_image_cap` = 64 MiB (syscall.rs:29948, :16847-16849) and `user_elf_window_check`
(arroyo:3809); aarch64 file cap 12,582,912 B (`IMAGE_CAP` xwin.rs:54, arroyo fit check `fcap` at the aarch64 xwin
build). The 4 MiB estimate leaves 8 MiB under the aarch64 cap.

## 6. Commit order, the test, what is not covered

Each commit leaves `./arroyo check` green on both arches (it type-checks the USER_CHECK_MATRIX rows, arroyo:6394,
on x86_64 and aarch64) and the named host suites green.

| # | commit | files | gate |
|---|---|---|---|
| C1 | vugface_core: `View::open_doc` + `GROUND_MM`, `journal::save_key`, `WHEEL_DETENT_DY`, moved from vug-view; vug-view calls them | vugface_core/src/{view,journal}.rs, tests/face.rs (+3 cases), vessels/vug-view/src/lib.rs | `cargo test -p vugface_core -p vug-view` (23 + 144 at the cut, + the new cases); `cargo check -p vugface_core --no-default-features`; the cube PNG sha unchanged |
| C2 | vein_ring3 heap: `MAX_SHIFT` from `una_abi::USER_WINDOW_BYTES` (26) instead of 23 [R2: 25, and the users are diag, holocron, net, una, midden, lumen; Stria and Aether carry their OWN heap copy: ROUND 2 §R2.5] | vein_ring3/src/heap.rs (+1 test: a 16 MiB layout served from an arena) | `cargo test -p vein_ring3`; `./arroyo check` |
| C3 | user-vug: the `vugcad` bin behind feature `cad`, deps, lock, build-std alloc, the two ELF-window link scripts, `res/` | unaos/crates/user-vug/** (main.rs untouched), arroyo USER_CHECK_MATRIX (two rows; the row format gains a feature field, e.g. `user-vug+cad`, parsed into `--features cad`) | `./arroyo check`; the four crystal images byte-equal to their pre-C3 builds on both arches (the `"z"` cliff guard) |
| C4 | arroyo: build and stage VUGCAD.ELF (x86: the build_user_una_x86 shape + `user_elf_window_check` + `una_res_stamp`; aarch64: `build_user_xwin_aarch64 user-vug VUGCAD "Vug CAD" --features cad --bin vugcad`) | unaos/arroyo | the builders print the window fit line; aarch64 build only |
| C5 [R2: DROPPED, type_core is not grown: ROUND 2 §R2.10] | the `.vug` type: MIME, `sniff_magic` row (`vug-doc version=`), EXT_TABLE row, TYPE_FACTS row; `res/app.res` doctypes | unaos/libs/sys/type_core/src/lib.rs, unaos/libs/sys/type_registry_core/src/lib.rs, user-vug/res/app.res | `cargo test -p type_core -p type_registry_core`; held until open point 5 is answered |
| C6 | the typist leg, its spec pin, docs: vug.md VUG-FACE-1 F2 clause, ring3.md §4 row, cad README line, LEDGER row | unaos/arroyo, the x86 spec, docs | the named test below |

THE NAMED TEST: `vugcad --selftest`, run by the shell's generic `run` verb (unaos/crates/kernel/src/shell.rs:5490 ->
`run_program` :6604, argv `[path, "--selftest"]` -> x86 `run_user_image_argv` syscall.rs:16884, 5 s bound) [R2: superseded by `bg` + a marker wait, ROUND 2 §R2.9], typed by
the existing `scripts/qmp_type.py` typist on an x86 QEMU leg with `UNAOS_WC=1` (the window path is the video stack),
in the `x86_install_typist` shape (arroyo:5857: wait for the desktop's marker, type `run /apps/VUGCAD.ELF --selftest`,
Enter). Zero kernel lines. The app's legs, all in one process:

1. open: the embedded 20 mm cube document text -> `doc_core::read` -> (C1) `View::open_doc` at the window size;
2. draw: `render` -> blit -> present; read the SURFACE back and count pixels that differ from `BACKGROUND` in
   ARGB order; must equal the Frame's non-background count and be > 0;
3. input: packed ring words through the app's own decode fn (the loop's): KEY_DOWN `t` opens the tree panel
   (`journal.panel`), one wheel detent moves the eye toward the model, a BUTTON bit-0 press/release at the cube's
   centre picks a triangle (`view.picked.is_some()`);
4. save: `files::probe`; if a surface exists: `save_text` -> `append(create)` -> read back -> byte-equal ->
   `doc_core::read` -> volume 8000 mm^3 to 1e-9 relative; else `save=skip(<why>)`;
5. `:: VUGCAD: selftest open=ok frame=<w>x<h> drawn=<n> blit=ok keys=ok wheel=ok pick=ok save=<ok|skip(..)>
   vol=<v> heap_peak=<B> ms=<n> -> PASS|SKIP|FAIL ::`, exit 0 / 2 / 1. A skipped leg makes the verdict SKIP, never PASS.

The leg's spec pins `:: VUGCAD: selftest ` ... `-> PASS ::` and `:: EXEC: run /apps/VUGCAD.ELF` ... `exit=0 ::`.
Mutation that turns it red: the blit writes RGBA unswapped (R and B not exchanged) -> leg 2 counts a mismatch ->
`blit=differs ... -> FAIL`, exit 1. A second: the decode drops the wheel's sign extension (`as u8` without `as i8`)
-> leg 3 `wheel=wrong-way -> FAIL`.

NOT covered: aarch64 at run time (COMPILE-ONLY: C3 / C4 build it, no Pi or virt leg runs VUGCAD); metal HID (real
buttons, wheel byte, trackpad); the x86 ceiling kill and the panic-path refusal (no fixture drives an OOM); large
models; OPEN_ARG delivery to a running instance; CLOSE_REQ; resize; frame time; the APPRES stamp and Quarry
opening a .vug (C5 held); the file leg on a QEMU leg with no writable home (SKIP, open point 8).

## 7. Open points

1. [R2: DECIDED by the seat, ROUND 2 §R2.11] The CAD image's name. VUG.ELF stays the crystal (section 1). `VUGCAD.ELF` makes the typed name `vugcad`; a
   person's typed name is the glass (R82), so the seat routes it.
2. Tab: the HID table types 0x09 (unaos/crates/kernel/src/drivers/xhci/mod.rs:101), but f2-ring-keys.txt (read at
   ebd115433) records no ring byte for it and mod.rs:236 names Tab as WC focus; whether a WC window receives a bare
   Tab was not settled from the code. Vug's Tab roads (fix card, proposal choice) are host photo roads with no UnaOS row.
3. The aarch64 free kernel heap at the desktop (no record found), hence the aarch64 heap and Study::budget figures;
   and a real-model case in vugface_core tests/heap.rs (an STL of known T) to replace the per-triangle estimate.
4. The 288 x 288 cap is mirrored, not published (user-una main.rs:102, user-midden :115, user-aether :112, user-lumen :183, user-stria :81, user-vug :1118 [R2]): a `FB_WIN_MAX_W/H` const in una-abi (BP-ring3-1's kind) would
   let the six apps read one number; making the kernel read it too is a kernel line, not in F2.
5. [R2: SETTLED, ROUND 2 §R2.1] Save is truncate-then-write until wholefile_core's replace rule (SAFE-SAVE S2..S7) exists and folds onto this
   line; READSIDE's `files::read_whole` also lives only on exec-readside.
6. [R2: SETTLED, type_core not grown] Whether C5's type_core / type_registry_core rows count against the kernel-growth gate (both crates link into the
   kernel image; no kernel source line changes). Held separate for that answer.
7. [R2: DECIDED, §R2.11] A missing argv[1] path as a new document targeted at it, and a dirty document when OPEN_ARG arrives (no host
   face rule exists for either; if wanted, they belong in the core beside `open_doc`).
8. Whether the typist leg's QEMU image has a session home with a writable volume (SYS_WHOAMI / PATH_WRITE); without
   one the selftest is SKIP, and the leg needs a login or a staged home to reach PASS. Also whether the knob-parity
   gate (`./arroyo gates` row image-line) accepts an arroyo-only typist knob.
9. [R2: DECIDED, §R2.11] CLOSE_REQ with a dirty document: the WM kills at 3000 ms (una-abi lib.rs:764); a save on close, or a DIALOG2
   alert (verb 20) asking, is a face decision not in the core.
10. [R2: SETTLED by design, §R2.7] Whether `SYS_INPUT_WAIT` returns for a mailbox frame (OPEN_ARG) or only for input; if only input, the idle park
   needs a bounded wait to see OPEN_ARG.
11. `WHEEL_DETENT_DY`'s value (the host's dy is a pixel scroll; one HID detent has no host equivalent); and the
   default preset on UnaOS while no modifier reaches ring 3 (Una cannot pan; Onshape can).
12. The dirty mark: the host shows `*` in the title (vug-view lib.rs:263-266); a ring-3 program-set title was not
   found in this read.
13. [R2: SETTLED, `bg` launch] The 5 s `run` bound on QEMU x86 for open + render + save: host time for these is milliseconds; QEMU time unmeasured.

---

# ROUND 2

This section is read at `4a64b98b8`, like round 1. Every `[R2]` mark above points here. The coordinator's twelve seat
decisions are taken as given; each subsection below says how the design meets one of them, from the code.

## R2.0 Commit order (supersedes section 6's table) [R3: SUPERSEDED by §R3.0]

Each commit leaves `./arroyo check` green on both arches and the named host suites green. D1 is a dependency owned
elsewhere, not an F2 commit.

| # | commit | files | gate |
|---|---|---|---|
| S1 | **SAFESAVE-R3**: the ONE ring-3 whole-file save and read, in `vein_ring3::files` (R2.1). Lands BEFORE the face | `unaos/libs/sys/vein_ring3/src/files.rs` (+ `files/whole.rs` if the file passes 400 lines), its tests | `cargo test -p vein_ring3`: one test per failure-table row (R2.1), each cutting a fake path store at that step; `./arroyo check` |
| S2 | the ring-3 heap's larger class (R2.5) | `unaos/libs/sys/vein_ring3/src/heap.rs` | `cargo test -p vein_ring3` (+1: a 16 MiB layout served from a fake grow); `./arroyo check` |
| S3 | `vein_ring3::win`: the ONE window landmark, create, info-page geometry and RGBA / XRGB present (R2.6) | `unaos/libs/sys/vein_ring3/src/{lib,win}.rs` | `cargo test -p vein_ring3` (the swizzle and the 15/16 size walk on host); `./arroyo check` |
| D1 | **KEYNAMECORE** (owed by the Stria line, not F2): `Named`, `NAMED`, `ring_byte`, `ring_key` and the CTRL bytes move out of `timeline_core::keys` into `unaos/libs/sys/keyname_core` (R2.6) | Stria line | its own suites |
| C1 | vugface_core takes every face decision both faces hold (R2.6); vug-view calls it | `unaos/libs/cad/vugface_core/src/{session,file,view,journal,raster}.rs`, `tests/{face,heap}.rs`, `vessels/vug-view/src/{lib,journal}.rs` | `cargo test -p vugface_core -p vug-view`; `cargo check -p vugface_core --no-default-features`; the cube PNG sha unchanged |
| C3 | user-vug: the `vugcad` bin (feature `cad`), its deps, lock, build-std `alloc`, named profile rows (R2.8), the two link scripts, `res/` | `unaos/crates/user-vug/**` (main.rs untouched), arroyo `USER_CHECK_MATRIX` + `check_user_arch` (R2.2) | `./arroyo check`; the four crystal images byte-equal before and after, on both arches |
| C4 | arroyo + builder: the explicit-parameter recipes (R2.2); `VUGCAD.ELF` built and staged on x86 only | `unaos/arroyo`, `unaos/builder/src/main.rs` | the x86 build prints its window-fit line; no aarch64 caller |
| C6 | the selftest leg (R2.9), its spec, docs (vug.md VUG-FACE-1 F2 clause, ring3.md §4 row, cad README, LEDGER row) | `unaos/arroyo`, `unaos/scripts/specs/x86-vugcad.spec`, docs | the named test |

C3 needs D1 on this line. If D1 has not reached the CAD line when C3 starts, C3 stops. It does not write the ring-key
table a second time.

## R2.1 The ONE save: swap + adopt, in `vein_ring3::files` [R3: WITHDRAWN. A ring-3 swap can leave neither file whole when two programs save one path, adopts a planted `.new`, and cannot keep owner / `grants:*` rows (reserved keys ring 3 can never set, vfs.rs:3567-3580). The save is one kernel operation, §R3.1; the attribute copy of step 2 is gone with the swap]

**Where it lives.** It goes in `vein_ring3::files`, not `wholefile_core`. The reasons are in the code:
- `wholefile_core` is on neither this line nor main; it lives on `exec-readside` (tip 0105c929a).
- Its header there (lib.rs:11-12) names the replace as owed (SAFE-SAVE S2..S7).
- The swap is syscall-bound: `PATH_W_RENAME`, `PATH_W_UNLINK`, `SYS_ATTR_*`. That is `vein_ring3`'s layer, and every
  ring-3 file reader already links `vein_ring3::files`.

When READSIDE folds, the pure half (the step order and the adopt decision, with I/O injected) can move into
`wholefile_core`, beside its read rule; the kernel's `put_file_atomic` (vfs.rs:4038-4060) can join it then. That is its
own row, and it changes kernel lines.

**What the kernel gives ring 3 today** (both arches, wherever `SYS_PATH_WRITE` is served):

| verb | effect | where |
|---|---|---|
| `PATH_W_TRUNC` on a `selfdiag` kernel | `put_file`: an existing file is UNLINKED, created, then written | selfdiag.rs:146-150; vfs.rs:4003-4011 |
| `PATH_W_TRUNC` on x86 without `selfdiag` | truncate in place (same inode) or create | x86 syscall.rs:30934-30941 |
| `PATH_W_RENAME` | rename `from` to `to` as the caller; native UnaFS only | una-abi lib.rs:2582-2606; vfs.rs:3775-3815 |
| `PATH_W_UNLINK` | unlink `path` as the caller | selfdiag.rs:136-141; x86 syscall.rs:30904 |

`PATH_W_RENAME`'s answers:
- `-ENOTSUP` when either end is not native UnaFS. This check runs BEFORE the source is looked up (vfs.rs:3785-3787).
- `-EEXIST` when `to` exists (vfs.rs:3793).
- 0 on success. The object id is kept, so its owner, grants and attribute rows travel (vfs.rs:3766).

`selfdiag` is on every aarch64 image and on the x86 / tegra / pi image lines (arroyo:8472-8474).

**The save: `files::replace(f, path, bytes, mime) -> Result<Saved, Refusal>`**, where `Saved { swapped: bool }`:

1. Write `<path>.new`: `PATH_W_TRUNC | PATH_W_MKDIRS` on the first chunk, then appends of at most `PATH_IO_MAX`
   (32 KiB) per call (files.rs:183-212's loop). Constraint: `path.len() + 4 <= PATH_IO_PATH_MAX` (255).
2. `SYS_ATTR_SET(<path>.new, una:type = mime)`. Then copy the old file's attribute rows onto `.new`: `SYS_ATTR_LIST(path)`
   gives the rows, and `SYS_ATTR_SET` writes each one except `una:type`. A row the kernel refuses is named, not fatal.
3. `SYS_STAT(<path>.new)`: the size must equal `bytes.len()`. Then read it back in 32 KiB steps and compare byte by byte.
4. **Probe and first commit in one call**: `PATH_W_RENAME(<path>.new -> path)`.
   - `0` means there was no `path` (a first save): done, `swapped = true`.
   - `-EEXIST` means native UnaFS with `path` present: go on to step 5.
   - `-ENOTSUP` means FAT or a foreign volume: take the FAT road.
   - Any other errno: unlink `.new` and refuse by name.
5. `PATH_W_UNLINK(path)`. If it is refused and `SYS_STAT(path)` still answers, unlink `.new` and refuse by name.
6. `PATH_W_RENAME(<path>.new -> path)`. Done, `swapped = true`.

**FAT road** (only after step 4 answered `-ENOTSUP`):
1. `PATH_W_TRUNC` write of `path`. On FAT this goes through `put_file`: unlink, create, write.
2. Read `path` back.
3. Unlink `<path>.new`.

The result is `swapped = false`. The corner line says `SAVED <NAME> (NO SWAP ON THIS VOLUME: A CUT CAN LOSE IT)`.

A `Files::Open` surface (SYS_OPEN, no PATH verbs) has no whole-file write: `O_CREAT` does not truncate (files.rs:214-232).
So `replace` refuses by name, `save: this kernel offers no whole-file write`. No truncating fallback is invented.

**The read: `files::read_whole(f, path, ceiling) -> Result<(Vec<u8>, Found), Refusal>`**
- `SYS_STAT(path)` first (55, served on both arches: x86 syscall.rs:2625 -> `sys_attrsurf`, aarch64 :6873). Allocate ONCE
  with `try_reserve_exact(size)`; a refusal is `Refusal::NoMemory(size)`. Then read to the size and one probe byte past it.
- `files::size` (files.rs:167) reads the whole file through scratch. It stays for `Files::Open` only.
- **Adopt on open**:
  - If `path` answers `-ENOENT` and `<path>.new` exists: native UnaFS renames `.new` to `path` and reads it
    (`Found::Recovered`); on FAT `.new` is read as is (`Found::RecoveredFat`, and the next save writes `path`).
  - If both exist, `path` is read and `Found::NewBeside` is returned. The face names it ("<NAME>.NEW IS BESIDE IT") and
    never adopts it over an existing file.
  - If neither exists: `Err(Refusal::Absent)`. The CAD face then opens a new document at that path (R2.11).
- **Also new**: `files::unlink(f, path)` over `PATH_W_UNLINK`, and `files::stat(f, path)`. The `next::` mirror
  (files.rs:21-33) is replaced by `una_abi::` names (lib.rs:1299-1307, :2605), because the numbers are on this line.

**Failure table** (native UnaFS, `selfdiag` or not):

| cut or failure at | on disk after | next open (`read_whole`) | on screen at save |
|---|---|---|---|
| step 1 (writing `.new`) | `path` old and whole; `.new` partial | reads `path`; names `.new` beside | refusal named, document stays dirty |
| step 2 (an attribute row refused) | as step 3 | | the row named; the save goes on |
| step 3 (read-back differs or short) | `path` old and whole; `.new` unlinked | reads `path` | `SAVE: READ-BACK DIFFERS` |
| between 3 and 5 (crash) | `path` old and whole; `.new` new and whole | reads `path` (old); names `.new` beside | |
| step 5 (unlink refused) | `path` old and whole; `.new` unlinked | reads `path` | `SAVE: <NAME> CANNOT BE REPLACED` |
| **between 5 and 6** (the cut window) | NO `path`; `.new` new and whole | ADOPTS `.new` (rename, then read) | |
| step 6 refused (`-EEXIST`: another writer made `path` in the window) | the other writer's `path`; `.new` new and whole (the only copy of this save) | reads `path`; names `.new` beside | `SAVE: <NAME>.NEW KEPT` |
| FAT road, during the `path` write | `path` absent or partial; `.new` whole | absent: reads `.new`; partial: reads the partial `path` (cannot be told apart) | the save was already named as not swapped |

**What crosses the swap** (native):

| what | effect | source |
|---|---|---|
| object | the saved file is the `.new` object; the old object is unlinked at step 5 | |
| owner | the saver (the creator of `.new`). In the saver's own home this is the same principal | |
| `grants:<p>` rows | carried only if `SYS_ATTR_SET` accepts them from the caller (not read here: open point R2-3); a refused row is named | |
| attribute rows | `una:type` set; others carried as above | |
| FILEVERSIONS ring | the OLD object's versions are RELEASED with its inode at the unlink, so a swap save keeps NO version of the previous contents | unafs fs.rs:2850-2854; versions.rs header: "`unlink` releases every version with the inode" |
| NSGEN | bumped by the rename | vfs.rs:3758-3759 |

Contrast: a truncate in place (x86 without `selfdiag`) keeps the inode and makes a version (versions.rs: "truncate_data
shrinking"). The swap trades the version history for safety against a cut. Open point R2-1.

## R2.2 Build recipes: exact arroyo and builder lines (C3, C4)

**aarch64 recipe** (arroyo:4655-4664 before, after; the rest of the function is unchanged):

```
before 4655  build_user_xwin_aarch64() {
before 4656      local crate="$1" name="$2" what="$3"; shift 3
after        build_user_xwin_aarch64() {   # $1 crate dir, $2 NAME, $3 what, $4 link script (in the crate dir), $5 bin, $6.. cargo args
after            local crate="$1" name="$2" what="$3" ld="$4" exe="$5"; shift 5
after            local tdir="${WORKSPACE_DIR}/crates/${crate}/target"; [ "$exe" = "$crate" ] || tdir="${tdir}/${exe}"   # a second bin of a crate builds apart

before 4661      RUSTFLAGS="-C link-arg=-T${WORKSPACE_DIR}/crates/${crate}/${crate}.ld -C link-arg=-z -C link-arg=max-page-size=0x1000 -C link-arg=-z -C link-arg=stack-size=0x40000" \
before 4662        cargo build --release -Z json-target-spec "$@"
after            RUSTFLAGS="-C link-arg=-T${WORKSPACE_DIR}/crates/${crate}/${ld} -C link-arg=-z -C link-arg=max-page-size=0x1000 -C link-arg=-z -C link-arg=stack-size=0x40000" \
after              cargo build --release -Z json-target-spec --target-dir "$tdir" --bin "$exe" "$@"

before 4664      local bin="${WORKSPACE_DIR}/crates/${crate}/target/aarch64-base/release/${crate}" f="${WORKSPACE_DIR}/target/${name}.ELF" out
after            local bin="${tdir}/aarch64-base/release/${exe}" f="${WORKSPACE_DIR}/target/${name}.ELF" out
```

The five callers (arroyo:4695-4699) each gain their own two words, so their paths and bytes do not change
(`tdir` equals the old directory when `exe` = `crate`):

```
build_user_lumen_aarch64()  { build_user_xwin_aarch64 user-lumen  LUMEN  "Lumen app"  user-lumen.ld  user-lumen  --features cryptocore; }
build_user_midden_aarch64() { build_user_xwin_aarch64 user-midden MIDDEN "Midden app" user-midden.ld user-midden; }
build_user_una_aarch64()    { build_user_xwin_aarch64 user-una    UNA    "Una IDE"    user-una.ld    user-una; }
build_user_aether_aarch64() { build_user_xwin_aarch64 user-aether AETHER "Aether app" user-aether.ld user-aether --target "${WORKSPACE_DIR}/aarch64-base.json"; }
build_user_stria_aarch64()  { build_user_xwin_aarch64 user-stria  STRIA  "Stria app"  user-stria.ld  user-stria  --target "${WORKSPACE_DIR}/aarch64-base.json"; }
```

There is NO `build_user_vugcad_aarch64` and no aarch64 caller (R2.4).

**x86 recipe**: there is no generic one today; each app has its own function (e.g. `build_user_stria_x86`,
arroyo:4556-4575). C4 adds the generic twin right after `build_user_stria_x86` and uses it for VUGCAD only. Moving the
other x86 apps onto it is owed in their own rows.

```
build_user_xwin_x86() {   # $1 crate dir, $2 NAME (target/<NAME>-X86.ELF), $3 what, $4 link script, $5 bin, $6.. cargo args
    local crate="$1" name="$2" what="$3" ld="$4" exe="$5"; shift 5
    local TOOLBIN; TOOLBIN="$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | awk '/host/{print $2}')/bin"
    local tdir="${WORKSPACE_DIR}/crates/${crate}/target"; [ "$exe" = "$crate" ] || tdir="${tdir}/${exe}"
    local f="${WORKSPACE_DIR}/target/${name}-X86.ELF"
    echo -e "${COLOR_YELLOW}⚡ Building x86 ring-3 ${what} (crates/${crate} --bin ${exe} → target/${name}-X86.ELF, ELF window)...${COLOR_RESET}"
    mkdir -p "${WORKSPACE_DIR}/target"
    cd "$WORKSPACE_DIR/crates/${crate}"
    RUSTFLAGS="-C link-arg=-T${WORKSPACE_DIR}/crates/${crate}/${ld} -C link-arg=-z -C link-arg=max-page-size=0x1000 -C link-arg=-z -C link-arg=stack-size=0x40000" \
      cargo build --release -Z json-target-spec --target "${WORKSPACE_DIR}/x86_64-unknown-none.json" --target-dir "$tdir" --bin "$exe" "$@"
    cd "$WORKSPACE_DIR"
    emit_user_syms "${tdir}/x86_64-unknown-none/release/${exe}" "${name}"
    "$TOOLBIN/llvm-objcopy" --strip-all "${tdir}/x86_64-unknown-none/release/${exe}" "$f"
    [ -s "$f" ] || { echo -e "${COLOR_RED}ERROR: ${name}-X86.ELF missing/empty — x86 ${name} build failed${COLOR_RESET}"; exit 1; }
    local pmach; pmach="$(od -An -tx1 -j18 -N2 "$f" | tr -d ' \n')"
    [ "$pmach" = "3e00" ] || { echo -e "${COLOR_RED}ERROR: ${name}-X86.ELF e_machine is ${pmach}, want 3e00 (EM_X86_64=62 LE)${COLOR_RESET}"; exit 1; }
    user_elf_window_check "$f" "${name}-X86.ELF"
    una_res_stamp "${WORKSPACE_DIR}/crates/${crate}" "$f"
    echo -e "${COLOR_GREEN}✅ x86 ring-3 ${what}: ${name}-X86.ELF${COLOR_RESET}"
}
build_user_vugcad_x86() { build_user_xwin_x86 user-vug VUGCAD "Vug" user-vugcad-x86.ld vugcad --features cad; }   # VUGF2
```

[R3: only in the two recipes whose image stages it, §R3.6] `build_user_vugcad_x86` is called on the five x86 lines where `build_user_stria_x86` is called today: arroyo:4872
(`launch_x86_64`), :5935 (`test_x86_64`), :10105 (`esp_x86`), :10170 (`vm_image`), :10219 (`fat_img`). Each gets the line
`    build_user_vugcad_x86  # VUGF2: target/VUGCAD-X86.ELF — staged as APPS/VUGCAD.ELF`.

**Check matrix** (C3). Two rows: one after arroyo:6397 (x86_64) and one after :6413 (aarch64). Each has its own feature
and its own target directory:

```
  "user-vug+cad  x86_64  ${WORKSPACE_DIR}/x86_64-unknown-none.json -C link-arg=-T${WORKSPACE_DIR}/crates/user-vug/user-vugcad-x86.ld -C link-arg=-z -C link-arg=max-page-size=0x1000"
  "user-vug+cad  aarch64 -                                        -C link-arg=-T${WORKSPACE_DIR}/crates/user-vug/user-vugcad.ld -C link-arg=-z -C link-arg=max-page-size=0x1000"
```

`check_user_arch` reads the `+feature` suffix (before, after):

```
before 6436          read -r _crate _arch _tgt _rustflags <<< "$_row"
after                read -r _crate _arch _tgt _rustflags <<< "$_row"
after                local _feat=""; case "$_crate" in *+*) _feat="${_crate#*+}"; _crate="${_crate%%+*}" ;; esac   # VUGF2: crate+feature, own target dir
before 6444          if RUSTFLAGS="$_rustflags" cargo check --release -Z json-target-spec $_targ_arg; then
after                if RUSTFLAGS="$_rustflags" cargo check --release -Z json-target-spec $_targ_arg ${_feat:+--features "$_feat" --target-dir "target/check-$_feat"}; then
before 6445              echo -e "${COLOR_GREEN}  ✅ ${_crate} (${_arch})${COLOR_RESET}"
after                    echo -e "${COLOR_GREEN}  ✅ ${_crate}${_feat:++$_feat} (${_arch})${COLOR_RESET}"
before 6447              echo -e "${COLOR_RED}  ❌ ${_crate} (${_arch}) FAILED to compile${COLOR_RESET}"
after                    echo -e "${COLOR_RED}  ❌ ${_crate}${_feat:++$_feat} (${_arch}) FAILED to compile${COLOR_RESET}"
before 6448              _failed="${_failed} ${_crate}"
after                    _failed="${_failed} ${_crate}${_feat:++$_feat}"
```

**Builder** (`unaos/builder/src/main.rs`, a host program, not the kernel):
- After the STRIA block (main.rs:1533-1542), a VUGCAD block in its shape: copy `target/VUGCAD-X86.ELF` to the ESP's
  `APPS/VUGCAD.ELF` when present, else print `VUGCAD: target/VUGCAD-X86.ELF absent`.
- In the DATA volume's list (main.rs:1641+), after the `AETHER-X86.ELF` row (:1668), the row
  `(target_dir.join("VUGCAD-X86.ELF"), "VUGCAD.ELF"),`.

## R2.3 Memory (supersedes section 4.4's pre-flight and budget)

**Footprint is the break.**
- `SizeClassHeap` never splits or merges blocks and never returns memory (heap.rs:9-14). A freed block waits on its
  class's free list (heap.rs:138-142).
- `usage()` counts live blocks by class size (heap.rs:104). It is NOT what the kernel has granted.
- The footprint is `SYS_SBRK(0) - base`. `base` is the `SYS_SBRK(0)` answer the app takes at `_start`, before its first
  allocation.
- `realloc` across classes allocates the new block, copies, then frees (heap.rs:166+), so it holds old + new while it
  runs.

**Room.**

    room = top - stack - 4096 - SYS_SBRK(0)

- `top` is the window's end: `USER_XWIN_VA_X86 + USER_WINDOW_BYTES` on x86, `args().window_base() + USER_WINDOW_BYTES`
  on aarch64.
- [R3: replaced by the link-time symbol `__una_stack_bytes`, §R3.4] `stack` is the app's own `PT_GNU_STACK` `p_memsz`, read from its ELF headers at `__ehdr_start`. That is the
  `-z stack-size` its build passed, so the app holds no literal for it.
- When the kernel memory job publishes `SYS_MEM_ROOM` (79) in una-abi, `room` is its answer; until then, the break
  arithmetic. user-vug writes no literal 79 (a hand-typed syscall number would be a second copy of the ABI).
- On x86 a per-slot ceiling below `top` exists and cannot be read (section 2.9 item 5). On the recorded desktops the
  window binds first (section 4.1). Below that, a crossing is the kernel's named oom kill until the memory job turns it
  into a refusal.

**What one allocation of `n` bytes can need.** The heap grows by `want = max(c + min(c, 4096), 65,536)`, where `c` is
`n` rounded up to its class (heap.rs:108-131, the grow at :119; GROW_MIN heap.rs:27). Every allocation the app sizes itself is
pre-flighted against `room >= need(n)`:
- before `render`: `3 x need(4 w h) + need(16 V)`, with V = the shown model's vertex count;
- a file read: `need(size)` from `SYS_STAT`;
- a save: the text, its read-back and the request buffer.

A failed pre-flight is named on the corner line (`NO ROOM: <N> B NEEDED, <R> B FREE`) and the document is untouched.

**What is counted** (288 x 288 granted window, n = 82,944 px; POCKET; an ESTIMATE, not measured on target):

| item | formula | exact B | in classes (upper) B |
|---|---|---|---|
| frame (rgba, inv_z, id) | 3 x 4n | 995,328 | 1,572,864 |
| per-frame `proj` Vec | 16 B per shown vertex (`Option<Sv>`, raster.rs:131-151) | 16 V | 16,384 (V <= 1,024, estimate) |
| model, document, one regenerate | measured non-frame part (section 4.2) | 94,165 | 188,330 |
| undo + redo history | `UNDO_DEPTH` (64, journal.rs:40) undo + up to 64 redo + 1 current Doc; D = "a few hundred bytes a statement" (journal.rs:38-39) x 15 statements = 4,500 (estimate) | 580,500 | 1,161,000 |
| save text + read-back | 2 x T, T = 547 (POCKET's text) | 1,094 | 2,048 |
| path request buffer | 16 + 255 + 32,768 = 33,039 | 33,039 | 65,536 |
| panic reserve | strip w x 28 x 4 (two text lines at 12 px pitch + 4) + 64 B message | 32,320 | 32,832 |
| waiter thread stacks (R2.7) | two `.bss` arrays (not heap) | 0 | 0 |
| **total** | | 1,736,446 + 16 V | 3,038,994 |

The 64 KiB refusal reserve of round 1 becomes this derived strip: 288 x 28 x 4 = 32,256 B, class 32,768.

**`UNDO_DEPTH` takes the caller's limit.** C1 adds `Journal::set_depth(n)`, defaulting to `UNDO_DEPTH`, so both faces
keep 64. The UnaOS face sets `n = min(UNDO_DEPTH, floor(room_share / (2 x D_now)))`, where:
- `room_share` is a quarter of the room left after the frame and the reserve;
- `D_now` is the current document's text size times the measured 8x text-to-Doc factor (estimate: open point R2-4).

**The study budget.** It is the caller's argument, computed when the call is made:

    Study::budget = floor((room_now - reserve) / 2)

- `room_now` is `SYS_MEM_ROOM`'s answer, or the break arithmetic.
- The /2 covers power-of-two rounding.
- It is never a constant and never a figure from a document. vugface_core does not link fea_core today, so no call site
  exists yet. Round 1's 30,378,027 B is only an example of this formula on one recorded desktop.

**Refusal strip.** It fits the granted width:
- `cols = floor(w / 8)` (the glyph advance, raster.rs:405-425).
- Text uses only the font's characters: the digits, the 26 capitals, `: _ / ( ) , [ ] > + ? . - !` and `o d f`
  (raster.rs:338-401).
- Line 1: `OUT OF MEMORY: <N> B`, 25 characters for a 10-digit N. Line 2: `ESC CLOSES`.
- A line longer than `cols` is cut at `cols`.

## R2.4 aarch64: COMPILE-ONLY, staged on no image

- VUGCAD has a check-matrix row on aarch64 (C3). Nothing builds an aarch64 image of it and no aarch64 image stages it
  (R2.2: no caller) until the kernel's per-program memory rule lands.
- Every aarch64 sentence in rounds 1 and 2 describes what the kernel code would answer: `SYS_SBRK`'s -ENOMEM
  (xwin.rs:390-405), the 48 MiB kernel heap (allocator.rs:42), `IMAGE_CAP` (xwin.rs:54). None of it is a run.
- The aarch64 ELF size is unmeasured. The 12,582,912 B cap remains the bar for the day it is staged.

## R2.5 C2: the heap's larger class, and who it touches

**The change.** `MAX_SHIFT` becomes the largest class that can fit the window at all:

    MAX_SHIFT = una_abi::USER_WINDOW_BYTES.ilog2() - 1 = 25   (32 MiB)

A 2^26 block would need the whole 64 MiB window, which also holds the image and the stack. Whether a given request
fits at run time is answered by the grow: `take` returns null when `SYS_SBRK` refuses (heap.rs:122). So the effective
limit is min(what is wanted, what fits the window). `CLASSES` goes from 20 to 22, and the free-list array grows by
16 B.

**The six programs that link this heap** (`#[global_allocator] static HEAP: vein_ring3::heap::Heap`):
user-diag main.rs:8, user-holocron :7, user-net :34, user-una :99, user-midden :112, user-lumen :98.
user-aether and user-stria carry their OWN copy of the heap (user-aether/src/heap.rs:58-59, user-stria/src/heap.rs:59-60).
That is a duplicate, and C2 does not touch it. user-big uses a bare `Sbrk` allocator (user-big main.rs:89-90).

**Effect.** A single request between 8 MiB and 32 MiB used to get null at once (heap.rs:78, :147). Now it reaches
`SYS_SBRK`:

| program | its own 8 MiB+ requests found | before | after |
|---|---|---|---|
| diag, holocron, net | none in their crates; plain allocations abort on null (`handle_alloc_error`) | abort | x86: granted, or the ceiling kill (a named toast) if past `XWIN_CEIL`; aarch64: granted or -ENOMEM -> abort as before |
| una, midden, lumen | `txt.rs` readers cap at `FACE_MAX` 4 MiB (una txt.rs:19, midden :22, lumen :27) and `try_reserve` in 32 KiB steps; a doubling Vec reaches the 8 MiB class at most, so unchanged | | unchanged |
| una (through git_core -> pixel_core) | pixel_core's decoders `try_reserve` (pixel_core lib.rs, png/decode.rs, jpeg.rs, gif.rs, webp.rs, svg.rs) | a decode over 8 MiB got a handled `Err` | x86: granted, or the ceiling KILL where it used to be a handled refusal, until the kernel memory job makes the ceiling a refusal; aarch64: granted, or -ENOMEM -> the handled `Err` as before |

## R2.6 ONE COPY: what C1 moves into vugface_core, and the two shared pieces

**C1 moves these from vessels/vug-view into vugface_core.** vug-view then holds only its std I/O behind a trait.

| decision | from | to |
|---|---|---|
| dispatch by extension: `vug` document; `stl`/`ply`/`obj` mesh; `png`/`jpg`/`jpeg` or `pixel_core::sniff` photo | lib.rs:75-87 | `file::kind_of(name, head) -> Kind` (pixel_core is already in the closure through zip_core). On `()` a photo is refused by name ("PHOTO: NOT ON THIS FACE", until F1-PHOTO) |
| the save target beside an opened mesh or photo (`with_extension("vug")`) | lib.rs:92 | `file::save_target(opened) -> String` (a str rule over `/`) |
| the typed-path rule (absolute as typed; relative beside the opened file) | vug-view journal.rs:18-26 | `file::beside(opened, typed) -> String` |
| the claimed rule (no target -> "no file"; an existing file not opened or written by the face -> refused by name) | lib.rs:249-253 | `Session::save` |
| the save sequence and its corner text (`save_text`, write, `mark_saved`, `claimed = true`, `disk = "saved <name>"`) | lib.rs:240-260 | `Session::save(&mut self, io: &mut impl DiskIo)`; the write is `io.replace` (host: `write_atomic`, lib.rs:271-288; UnaOS: `vein_ring3::files::replace`) |
| Save As: the field keys, the armed overwrite, `.vug` added, the old target restored on failure | lib.rs:295-366 | `Session::save_as_key` / `save_as_enter` |
| the key order: help -> `X::line_key` (a Face row: deviation's `:` line, host only) -> save-as field -> save predicate -> `View::key` -> `X::follow` | lib.rs:142-153 | `Session::key` |
| `take_photo` BEFORE `journal.load`: the photo statement and its line removed, kept off the journal | lib.rs:447-456, called at :211 | `file::take_photo(doc) -> (Doc, Option<(String, f64)>, Option<H>)`; the path is resolved through `file::beside`. `photo_text` (lib.rs:481+) becomes a Face row `X::save_bytes` (identity on `()`) until F1-PHOTO |
| open over the ground quad, `GROUND_MM` (lib.rs:204), home on what is shown | lib.rs:204, :219-235 | the constructor `Session::open_doc(doc, size, preset) -> Result<(View<X>, Model), String>` |
| the title and its dirty mark | lib.rs:263-266 | `Session::title()` |
| the opening size (800, 600) | vug-view main.rs:48 | `OPEN_SIZE`; the UnaOS face walks down from it (below) |
| the wheel detent | (new) | `WHEEL_DETENT_DY` beside `Input::Wheel` |
| **the click picks what is drawn** | view.rs:431 picks against the model passed in; a document passes the GROUND quad (lib.rs:157-160 with `Viewer::new(ground)`, :222), while `render` draws `design.shown()` (raster.rs:113-114) | the click resolves against `design.shown()` when present, the render's rule. A behaviour change on the host too; tests/face.rs gains a document-pick case |
| Save / close of a dirty document asks; the three answers | (new, seat R2.11) | `Session::must_ask()`, `Session::answer(Ask, Button)`; the text and the button labels live in the core |

`trait DiskIo { fn exists(&self, p: &str) -> bool; fn read(&mut self, p: &str) -> Result<Vec<u8>, String>; fn replace(&mut self, p: &str, b: &[u8], mime: &str) -> Result<bool, String>; }`
(`Ok(true)` = the swap road). vug-view's `Viewer` keeps `model`, a `Session`, its photo and deviation roads behind
`impl Face for Ext`, and its std I/O.

**Ring-byte to key name: no new table.** The map exists once: `timeline_core::keys::{NAMED, ring_byte, ring_key}`
(keys.rs:440-575 at ebd115433). It is on the Stria line, not on main or this line, and it lives in a media crate.
- D1 (KEYNAMECORE) moves `Named`, `NAMED`, the CTRL byte constants, `ring_byte` and `ring_key` into a neutral new crate,
  `unaos/libs/sys/keyname_core` (no_std, no deps). timeline_core re-exports them. The Stria line's owner (the rmbp seat,
  the `exec-rmbp-striafacehelp` lane) moves it.
- The CAD face then maps:
  - `ring_key(b)` -> `(Key, mods)`;
  - a `Key::Char(c)` with mods 0 -> `Input::Key` of that one character;
  - a `Key::Named(n)` -> `Input::Key(NAMED[n].1)` (its GTK spelling, the spelling vugface_core reads);
  - anything with mods != 0 -> dropped (Vug binds no Ctrl chord).

**One surface writer: `vein_ring3::win`** (S3), for Vug, Aether and Stria. It holds:
- `landmark_base()`: ONE copy of the window base: `USER_BASE_X86` on x86, the args page's `window_base` elsewhere. Today
  each app has its own copy (user-stria main.rs:156-169, user-una main.rs:948-958, and others).
- `Win::create_largest(wish: (u32, u32)) -> Result<Win, i64>`.
- `Win::geometry() -> (w, h, stride)` from the RO info page entry at `0x40 + r * 0x20`: magic `UWIN`, id, w, h, stride,
  size, offset (x86 syscall.rs:3306-3330; the aarch64 layout is the same by its doc).
- `present_xrgb(&[u32])`: Stria's `0xFF00_0000 | c` (user-stria main.rs:180-186).
- `present_rgba(&[u8], w, h)`: `0xFF << 24 | r << 16 | g << 8 | b` per pixel, rows at the granted stride.

Aether's and Stria's move onto it is owed in their own lanes' rows. F2 adds only the module and its first caller.

**No new literal 288.** [R3: no walk-down; §R3.5] `create_largest` asks for `OPEN_SIZE` and steps both sides down by 15/16 while
`SYS_WIN_CREATE` answers `-EINVAL`. A refused size costs nothing: the geometry test comes before any allocation
(x86 syscall.rs:3573-3575). From 800 x 600 the walk takes 17 refusals and keeps 284 x 213 at the 288 cap. The granted
geometry is then read from the info page, never assumed. A published cap constant would remove the walk (open
point R2-2).

## R2.7 Idle wake, the Save road, and close

**Idle wake.** One futex word, `wake: AtomicU32` with bits INPUT and MAIL. The main loop waits on it with
`SYS_FUTEX(FUTEX_WAIT, &wake, 0)` (una-abi lib.rs:222).

| thread | loop |
|---|---|
| input waiter | `SYS_INPUT_WAIT` (it dequeues nothing, lib.rs:226-228). Set INPUT and `FUTEX_WAKE`. Then wait on `drained` until the main loop has drained the ring, so it does not spin while the ring is non-empty |
| mailbox waiter | the only caller of `una_abi::mbox_recv(.., 0, keep)` (blocking; lib.rs:3518) after start-up, into a one-frame slot. Set MAIL and `FUTEX_WAKE`. Wait on `slot_free` until the main loop has taken the frame |
| main | swap `wake` to 0. If it was 0, `FUTEX_WAIT`. If INPUT: drain `SYS_INPUT_POLL` to `-EAGAIN`, then post `drained`. If MAIL: take the frame (`BUS_VERB_OPEN_ARG`, lib.rs:3181), then post `slot_free`. Render once if anything asked for a redraw |

Notes:
- Both waiters run on `SYS_THREAD_SPAWN` (lib.rs:205-208) with `.bss` stacks (the crystal's pattern).
- The menu publish (`bus_ask`, lib.rs:3492) happens BEFORE the mailbox waiter starts, so no `MRECV` reply is taken by the
  wrong thread.
- The drain has no fixed 64-event bound. It runs to `-EAGAIN`, but stops early once the time since the pass began
  exceeds the last render's measured time, so input and drawing share the time and a pointer flood cannot freeze the
  frame (the UVUG-9 signature, user-vug main.rs:2410).

**Save / Save As road: the app menu** (APPMENU, una-abi lib.rs:733-752).
- At start the app publishes `BUS_VERB_MENU_PUBLISH` (7) with `File > Save (id 1)`, `Save As (id 2)`, `Close (id 3)`.
- A pick arrives as `INPUT_EV_MENU_PICK` (8) with the item id. It is delivered on both arches (video/appmenu.rs:192,
  :195).
- Save runs `Session::save`. Save As opens the core's Save As field (typed path, R2.6); there is no file picker
  (section 2.9 item 2).
- Plain `s` still saves through the core's predicate. Menu items carry no shortcut field (`MenuWireItem`,
  lib.rs:789-796), so Cmd+S still has no server.

**Close and a dirty document.** [R3: the bound pauses while the app's own sheet is up, §R3.2]

| case | x86 + wc | x86 without wc | aarch64 |
|---|---|---|---|
| a close request arrives | `INPUT_EV_CLOSE_REQ` (`app_quit_request`, `#[cfg(feature = "wc")]`, x86 syscall.rs:30267-30278). Clean: exit 0. Dirty: the Save / Don't Save / Cancel sheet (R2.11) within the 3000 ms bound (lib.rs:764) | no close request exists | not staged (R2.4); the kernel sends no close request there |
| the bound passes with the sheet still up | the WM kills the app; the edits since the last save are lost, and the file on disk is whole (R2.1) | | |

Seat decision R2.11 asks for a dialog on close. The 3000 ms kill bound means an unanswered sheet ends the app; the file
on disk stays whole, but the edits are lost. That conflict is open point R2-5.

## R2.8 Profile and build-std (supersedes section 1's profile row)

- `.cargo/config.toml`: `build-std = ["core", "compiler_builtins", "alloc"]`, keeping
  `build-std-features = ["compiler-builtins-mem"]`. These are the three standard-library packages built from source.
  The crystal links `core` and `compiler_builtins` and no `alloc`.
- The root profile stays `opt-level = "z"`, `panic = "abort"`, `lto = true` (Cargo.toml:42-45).
- One override row per CAD package, by name, so no row can match `core`, `compiler_builtins`, `alloc` or `una-abi`:

```
[profile.release.package.vugface_core]  opt-level = "s"
[profile.release.package.doc_core]      opt-level = "s"
[profile.release.package.brep_core]     opt-level = "s"
[profile.release.package.sketch_core]   opt-level = "s"
[profile.release.package.mesh_core]     opt-level = "s"
[profile.release.package.geom_core]     opt-level = "s"
[profile.release.package.make_core]     opt-level = "s"
[profile.release.package.scan_core]     opt-level = "s"
[profile.release.package.palette_core]  opt-level = "s"
[profile.release.package.zip_core]      opt-level = "s"
[profile.release.package.git_core]      opt-level = "s"
[profile.release.package.crypto_core]   opt-level = "s"
[profile.release.package.pixel_core]    opt-level = "s"
[profile.release.package.vp8_core]      opt-level = "s"
[profile.release.package.raw_core]      opt-level = "s"
[profile.release.package.yuv_core]      opt-level = "s"
[profile.release.package.svg_core]      opt-level = "s"
[profile.release.package.font_core]     opt-level = "s"
[profile.release.package.probe_core]    opt-level = "s"
[profile.release.package.vein_ring3]    opt-level = "s"
[profile.release.package.keyname_core]  opt-level = "s"
[profile.release.package.libm]          opt-level = "s"
```

(TOML spells each row as a table header with its key on the next line.) The vugcad bin's own code is the root package,
so it shares the crystal's `"z"`. The guard is C3's byte compare of VUG / VUGC / VUGX / VUGK on both arches.

## R2.9 The test (supersedes section 6's named test)

**Staging and launch.** [R3: login + unafs, and the marker check, §R3.3]
- Knob: `UNAOS_VUGCADTYPIST=1` on `./arroyo test <secs>` (x86 QEMU, `test_x86_64`, arroyo:5925). It is arroyo-only, like
  `UNAOS_INSTTYPIST` (arroyo:6147-6158).
- It selects `scripts/specs/x86-vugcad.spec`, the `UNAOS_SPLASHLANE` pattern (arroyo:5494).
- It arms `x86_vugcad_typist` beside the install typist. The sidecar `target/vugcad-typist.log` is removed first and
  unconditionally (the PTRPRESS rule, arroyo:6131).
- `test_x86_64` builds VUGCAD (R2.2) and the builder stages `APPS/VUGCAD.ELF` (R2.2).
- No `UNAOS_WC`: `SYS_WIN_CREATE` is always compiled on x86 (syscall.rs:2590-2592), and the test reads the app's own
  surface, not the panel.
- The typist holds on `[crispy] theme=` and `:: zeolite: resolver bound :53` (the markers of arroyo:5867), then types
  `bg /apps/VUGCAD.ELF --selftest` and Enter.
- `bg` (shell.rs:6172 -> `bg_program` :6936) passes argv and detaches, so there is no 5 s bound. The leg's wall is
  `<secs>`, and the spec waits for the app's own line.

**The legs, one process.**

1. **geometry**: `Win::create_largest(OPEN_SIZE)`. Read the info page entry; print `geom=<w>x<h> stride=<s>`.
2. **open**: `fixtures::POCKET`, moved from tests/heap.rs:107 into vugface_core so the test and the app read ONE copy ->
   `doc_core::read` -> `Session::open_doc` at the granted size. The body's volume must be 12000 - 100 pi to 1e-9
   relative.
3. **blit**: `render`, `present_rgba`, then read the surface back. For EVERY pixel, the surface word must equal
   `0xFF << 24 | r << 16 | g << 8 | b` of the Frame's RGBA (alpha fixed at 0xFF), with mismatches = 0. Count the pixels
   that differ from `BACKGROUND`: `drawn > 0`.
4. **wheel**: a `MOUSE_ABS` word to the centre. `eye_dist = |camera.eye - centre(shown)|` (view.rs:148-149, :293-296).
   - Pack `INPUT_EV_WHEEL` with payload `+1` (away), through the app's own decode -> `Input::Wheel`: `eye_dist` must fall.
   - Pack payload `0xFF` (`-1` as `i8`): `eye_dist` must rise.
   - Print both distances.
5. **pick**, with the tree panel out of the way:
   - KEY_DOWN `t` -> `journal.panel == true`; `t` again -> `false` (the `panel` field, journal.rs:331).
   - BUTTON words bit 0 down / up at the centre pixel, where the home view looks at the plate's centre (20, 15, 5) along
     (+1, -1, +1).
   - That ray meets z = 10 at (25, 10, 10). This lies inside the 40 x 30 plate and 7.07 mm from the pocket's axis,
     outside its r = 5, so it hits the top face.
   - Assert `view.picked == Some(t)`, and that `view.hit(shown, cx, cy)` gives triangle t at z = 10 within 1e-6, NOT the
     ground (z = 0). This needs C1's pick-what-is-drawn.
6. **save**: `files::probe`.
   - `Path`: the target is `<home>/vugcad-selftest.vug`.
     - First `Session::save` (step 4's first-commit road), `read_whole`, byte-equal, `doc_core::read`, volume equal.
     - An edit (`u` then `U`, so the text is equal), then a second `Session::save`. This one is the swap road, since the
       target exists.
     - Read again. Then `files::unlink` the target and any `.new`, and check both are absent.
   - `Open` -> `save=skip(open-surface)`. `None(e)` -> `save=skip(no-surface:<e>)`.
   - A home that refuses the write (`-EACCES` / `-EROFS` / `-ENOTSUP` on the first chunk) -> `save=skip(home-read-only)`.
7. **heap**: `foot=<SYS_SBRK(0) - base>` and `peak=<usage().1>`.

Line: `:: VUGCAD: selftest geom=<w>x<h> open=ok vol=<v> blit=ok drawn=<n> wheel=ok(<d0>,<d1>,<d2>) pick=ok(z=<z>)
save=<ok|skip(..)> foot=<B> peak=<B> -> PASS|SKIP|FAIL ::`. Exit 0 / 2 / 1. A skipped leg makes the line SKIP, never
PASS. The spec pins `:: VUGCAD: selftest ` and `-> PASS ::`.

**Mutations that turn it red:**
- The blit writes RGBA unswapped -> leg 3 mismatches > 0 -> `blit=differs(<n>) ... -> FAIL`.
- The decode reads the wheel payload `as u8` without `as i8` -> `-1` arrives as 255 -> leg 4 `wheel=wrong-way -> FAIL`.

**NOT covered:**
- aarch64 at run time (compile-only, R2.4).
- Metal HID: real buttons, the wheel byte, the trackpad.
- The x86 ceiling kill and the panic-path strip: no fixture drives an OOM.
- The FAT save road; the cut windows of R2.1 (the host tests in S1 cover them, the target does not).
- Large models; frame time.
- OPEN_ARG to a running instance; the menu pick; CLOSE_REQ and the dirty-close sheet.
- Resize; the APPRES stamp and a Quarry double-click.

## R2.10 The file type (C5 dropped)

**`type_core` is not grown** (the kernel links it). Files Vug writes carry `una:type` = the Vug MIME through
`SYS_ATTR_SET` (51, ATTRSURF, una-abi lib.rs:938-1000; served on both arches, x86 syscall.rs:2625, aarch64 :6873). It is
step 2 of R2.1, and the key is `una_abi::attr_keys::TYPE` (kernel filetype.rs:30-31). The attribute leads the kernel's
type order (filetype.rs:8), so such a file reports the Vug MIME. On FAT the set answers `-ENOTSUP` (lib.rs:1000) and the
file stays by extension and content: `text/plain`.

**Does APPRES accept a doctype absent from TYPE_FACTS? Partly.** `res/app.res` `doctypes=<mime>` is read into the app
record (appres.rs:117, :214) and cached on its signature object (:234-235). But `publish_doctypes` writes the program
into a type's `una:apps` only when `/system/filetypes/<leaf>` ALREADY exists (appres.rs:283-296: `if mt.stat(&obj).is_err()
{ continue; }`). The type objects are built from `known_types_in` (assoc.rs:139-160), which is:
- `TYPE_FACTS`,
- the BUILT-IN apps' doctypes (`builtin_doctypes`, type_registry_core lib.rs:95-103),
- and the objects already in the directory (a type a user added, assoc.rs:9).

A ring-3 program's declared type is not in that list. So a Vug MIME absent from TYPE_FACTS gets no opener: `registrants`
(appres.rs:713-728) finds no `una:apps` line, and a double-click does not reach Vug. The no-server item stands, and the
remedy is a seat ruling (open point R2-6). The MIME spelling is also open; this design writes `model/x-vug`, whose leaf
`model-x-vug` maps back through `type_core::mime_leaf`.

## R2.11 The seat's behaviour decisions, as the design carries them

- **Name.** A person sees "Vug": `res/app.res` `name=Vug`, the window title `Vug — <NAME>` (`Session::title`). The image
  is `VUGCAD.ELF`.
- **Typing `vug`.** It should reach the CAD app once the crystal is renamed as a fixture. That rename is kernel-side and
  is NOT done here. The row to queue (docs/dev/QUEUE.md):

  > VUGRENAME — the crystal demo becomes a fixture image (e.g. `VUGDEMO.ELF`) and the typed name `vug` resolves to
  > `VUGCAD.ELF`. Kernel sites at 4a64b98b8: shell.rs:2965 (`vug` -> VUG.ELF), WINX-8 (x86 syscall.rs:19327-19450),
  > aarch64 `uvug_witness` (:10898) and BGRUN-ST (:10555, :10704), and the wm title tests (wm.rs:26836 and siblings);
  > arroyo `build_user_vug_*` and the builder's VUG rows (main.rs:1316-1325, :1643). Owner: the kernel lane; after F2's C4.
- **A missing path.** argv[1] naming no file (after `read_whole`'s adopt, R2.1) opens a NEW empty document targeted at
  that path, claimed. The first save writes it (step 4's first-commit road).
- **OPEN_ARG on a dirty document**, and close on a dirty document (x86 + wc): DIALOG2 `BUS_VERB_SHEET` (21) on the
  window. Message `SAVE CHANGES TO <NAME>?`; buttons left to right `Don't Save`, `Cancel`, `Save` (the default is the
  last, una-abi lib.rs:1846-1851; at most 3, :1851). The answer arrives as `INPUT_EV_DIALOG_ANSWER` (11), served by
  video/dialog.rs:745-760.
  - Save: `Session::save`, then proceed.
  - Don't Save: proceed.
  - Cancel: stay.
  - A failed save is Cancel with the refusal named.
- **Opening camera.** The three-quarter view: `View::home`, the isometric view from (+1, -1, +1) (view.rs:310-311),
  which `open_doc` already calls. The navigation preset stays `Preset::Una`.

## R2.12 Small mismatches fixed in place (marked [R2] above)

- GROUND_MM is lib.rs:204.
- The Cargo feature lines are 59-74.
- SIX apps hold a literal 288, with their lines.
- PGUP/PGDN are in the key table.
- The refusal strip fits the width and the font.
- `open_doc` is a constructor returning `(View, Model)`.
- The fixed 64-event drain and the 64 KiB reserve are derived (R2.7, R2.3).
- C2's user list is six programs.
- The profile `"*"` row is replaced by named rows.
- CLOSE_REQ is x86 + wc only.
- Atomic replace has a server.
- The budget figure is an example only.

## R2.13 Open points remaining

- **R2-1.** [R3: replaced by the kernel replace's owed work, §R3.1] The swap save releases the old file's FILEVERSIONS ring (R2.1). Either accept it, or have the seat rule on
  a version-keeping replace: a native in-place truncating write keeps the inode, but on a `selfdiag` kernel
  `PATH_W_TRUNC` unlinks.
- **R2-2.** [R3: DECIDED, `WIN_LEGACY_MAX_EDGE`, §R3.5] A published window cap (`FB_WIN_MAX_W/H` in una-abi) would replace the 15/16 size walk. The kernel's own
  copy reading it is a kernel line.
- **R2-3.** [R3: ANSWERED, no: reserved keys, vfs.rs:3567-3580; moot] Whether `SYS_ATTR_SET` lets a file's owner write `grants:<p>` rows, so the swap can carry them. Not read.
- **R2-4.** The text-to-Doc memory factor behind `Journal::set_depth`. There is no measurement; a vugface_core heap case
  (undo history of N edits) would give it.
- **R2-5.** [R3: DECIDED, K2, §R3.2] CLOSE_REQ's 3000 ms bound against a person answering the save sheet: the kill can come first. This is the
  WM's rule, not the app's.
- **R2-6.** A Vug MIME's type object: a TYPE_FACTS row (type_registry_core, which the kernel links), or a type object
  that ring 3 or the installer creates under `/system/filetypes`. The spelling (`model/x-vug` here) is also open.
- **R2-7.** D1 (KEYNAMECORE) must reach the CAD line before C3.
- **R2-8.** The aarch64 free kernel heap and the aarch64 ELF size: unmeasured, and moot until R2.4's rule lands.
- **R2-9.** Whether the knob-parity gate accepts the arroyo-only `UNAOS_VUGCADTYPIST`, and whether the QEMU leg has a
  session home (without one, the save leg is SKIP).
- **R2-10.** `WHEEL_DETENT_DY`'s value.

---

# ROUND 3

This round is read at `4a64b98b8`, like rounds 1 and 2; the sibling designs it cites are read from their working
copies (SBRKCEIL `/home/pmes/src/github.com/pmes/exec/scratch/sbrkceil/DESIGN.md`, BIGWIN `.../scratch/bigwin/DESIGN.md`)
and the UnaFS replace from `exec-unafsreplace` (tip 73752d5a3). Nothing was built or run. Kernel code shapes below are
for the executor; exact text is given where the seat asked for it (una-abi, the close bound, the recipes).

## R3.0 Commit order (supersedes §R2.0)

| # | commit | owner | depends on | gate |
|---|---|---|---|---|
| K1 | **PATHREPLACE**: `PATH_W_REPLACE` on `SYS_PATH_WRITE` -> `MountTable::put_file_atomic` under the caller (§R3.1) | kernel / fs lane | SBRKCEIL step 1 (`usermem`, for the body's charge) | `./arroyo check`; a `tests pathreplace` fixture (R80: a fixture, never at boot) per §R3.1's table rows that QEMU can drive (first save, second save, read-back refusal by a planted short read is NOT drivable: host test instead); `./arroyo test` |
| K2 | **CLOSEHOLD**: the close bound does not count while the app's own sheet is up (§R3.2) | kernel / wm lane | none | `./arroyo check`; `tests appmenu` unchanged |
| K3 | **WINEDGE**: `WIN_LEGACY_MAX_EDGE` published in una-abi; the kernel's six `FB_WIN_MAX_*` read it (§R3.5) | kernel lane | none | `./arroyo check` (both arches) |
| S1 | `vein_ring3::files`: `replace` as ONE call, `unlink`, `stat`, `read_whole` sized once; no `.new`, no adopt, no probe (§R3.1) | F2 | K1 (until K1, `replace` answers the kernel's `-EINVAL` by name) | `cargo test -p vein_ring3`; `./arroyo check` |
| S2 | the heap's larger class (§R2.5, unchanged) | F2 | | as §R2.0 |
| S3 | `vein_ring3::win`: create (wish, then the legacy edge once), geometry by window id, the RGBA / XRGB present (§R3.5) | F2 | K3 | `cargo test -p vein_ring3`; `./arroyo check` |
| D1 | KEYNAMECORE (§R2.6, unchanged) | Stria line | | |
| C1 | vugface_core takes the face decisions (§R2.6; `DiskIo::replace` is now `files::replace`'s one call) | F2 | | as §R2.0 |
| C3 | the `vugcad` bin, deps, named profile rows, build-std, link scripts, `res/`, the stack symbol (§R3.4) | F2 | D1 | as §R2.0 |
| C4 | arroyo + builder: the parameterised recipes with the stack variable (§R3.4), VUGCAD built in the two staging recipes (§R3.6) | F2 | | as §R2.0 |
| C6 | the login + unafs selftest leg (§R3.3), spec, docs | F2 | K1, K2 not needed for the test, the marker check of §R3.3 made once | the named test |

## R3.1 The save is ONE kernel operation

### What `MountTable::put_file_atomic` does today (vfs.rs:4038-4060), read with its backends

Steps: `put_file(<path>.new)` (vfs.rs:4003-4011: an existing `.new` is unlinked, then `create`, then `write_all_at` in
64 KiB writes), `read_back(<path>.new)` (stat size + 64 KiB reads, :4063-4080), `unlink(path)`, `rename(<path>.new,
path)`; a backend with no rename answers `Unsupported` and the data is `put_file`d straight to `path` (`Ok(false)`).
It is one body, always compiled on both arches (vfs.rs:3997-4001), so it behaves the SAME on the `selfdiag` and the
non-`selfdiag` kernel: the flavours differ only in what the OLD `PATH_W_TRUNC` does (selfdiag `put_file` vs x86's
truncate in place, §R2.1), not here. It holds no lock across its steps (:4027-4031: "a caller serializes the writers").

| kept / lost today | native UnaFS (`NativeBackend`, vfs.rs:1728+) | FAT (`FatBackend`, vfs.rs:1269+) |
|---|---|---|
| inode / object id | LOST: the saved file is the `.new` object (`create_file`, :1866-1868); the old inode is released by `unlink` (:1943-1956 -> unafs fs.rs:2850-2864: data, spilled attributes, inode, map slot) | no ids (directory entries); the entry is the renamed `.new` entry (`rename_entry` same parent, :1555-1578) |
| versions (FILEVERSIONS) | LOST: the old inode's ring goes with it ("`unlink` releases every version with the inode", unafs versions.rs header); the new file has none (a fresh create + write makes none) | none exist |
| owner | REPLACED by the saver: `create` stamps `owner = principal` (:1873-1881) unless the kernel creates or the parent is under a system tree (ROOTACL) | none (ROOTACL / `write_veto` gate the volume) |
| `grants:*` rows | LOST with the old inode; reserved keys only the kernel sets (vfs.rs:3567-3580), so no ring-3 caller can put them back | none |
| other attributes (`una:type`, ...) | LOST with the old inode | none (attribute calls answer `-ENOTSUP`) |
| a grantee's save | `create(.new)` asks the PARENT directory's write ACL (:1855-1857): a person granted write on the FILE but not on its folder cannot save at all; one granted both becomes the file's owner | the volume's gate |
| `NoSpace` | the whole new contents must fit beside the old (the old keeps its blocks until the unlink): `put_file(.new)` fails, `.new` unlinked, `path` untouched, `Err` | same shape; FAT free clusters |
| cut during `.new` write | `path` old and whole (each MountTable op is one CoW transaction, :4030-4031); `.new` partial | `path` old; `.new` partial; FAT has no transaction: a cut inside one op can leave lost clusters or a torn entry |
| cut after read-back, before unlink | `path` old and whole; `.new` new and whole | same, no transaction |
| **cut between unlink and rename** | NO `path`; `.new` whole. Only prefs' `read_domain` adopts it (prefs.rs:36); every other reader sees the file missing | same |
| cut after rename | new and whole | same, no transaction |
| two writers of one path | no lock: their `.new` writes and swaps interleave; one read-back can pass over bytes the other then replaces | same |
| a planted `.new` | `put_file(.new)` unlinks it first under the caller: a `.new` the caller cannot unlink refuses the save (nothing adopted) | same |

Where this is weaker than "inode, versions, owner, grants and attributes kept; old or new whole after any cut": inode,
versions, owner, grants, attributes, the grantee's save, and the cut window between unlink and rename. All of it is
**the kernel replace's owed work** (the S3 arc): bind the body to the UnaFS crate's `replace_fresh` (exec-unafsreplace
fs.rs:3553: ONE transaction, "never neither, never both", a new inode with `attributes` in its first write), which is
being changed under UNAFSPERMIT to carry the version ring and keep the replaced contents as the newest version; the
kernel passes the old inode's rows (owner and `grants:*` included, the kernel being allowed them) as `attributes`. The
inode id still changes under `replace_fresh` (its doc: "a NEW inode — the old id is invalidated"); `replace_data`
(same file: same id, same attributes, `keep_version`) is the crate verb that keeps the id, named here for the S3 arc's
choice. When the S3 arc lands, `PATH_W_REPLACE`'s body changes and nothing in ring 3 does. FAT stays weaker by nature:
no transaction, no rows to keep.

### The flag: `PATH_W_REPLACE` (K1) [R3c: the native body, the lock, the charge and the answer are rewritten in §C-K1 and §C-ABI]

Chunking: the SMALLEST correct shape is no chunking and no kernel-held object. The request carries only the path
(SELFDIAG layout, no data); the body is `SYS_PATH_WRITE`'s third and fourth arguments, a pointer and a length into the
caller's own memory. Those two arguments are unused by every write today (x86 `sys_pathio` passes them only as the
read's out buffer, syscall.rs:30059-30063; aarch64 the same, :26100-26103; x86 non-selfdiag `sys_pathwrite` takes only
`a0, a1`, :30968). The arch layer copies the body into ONE kernel `Vec` for the call, CHARGED first to the caller's room
through SBRKCEIL's `usermem` (`ask(Ask { slot, pool: Pool::Heap, bytes: len, kernel_extra: 65_536 /* read_back's one
chunk */, limit: u64::MAX, what: What::Write })`, SBRKCEIL §R4), committed, and released when the call returns. No
staging object outlives the call, so nothing needs freeing at exit and no begin/append/commit state exists. A body the
budget refuses is `-ENOMEM` with usermem's one refusal line; there is no fixed size cap (R90).

**una-abi (GUARDED): every added line, exact text.** [R3c: SUPERSEDED by the final block in §C-ABI] Nothing existing changes. Appended at the file's tail. At
`4a64b98b8` the line before is the file's last line, :3659:

```
const _: () = assert!(BUS_VERB_R3PREF_UNSET == BUS_VERB_R3PREF_SET + 1 && BUS_VERB_R3PREF_UNSET < BUS_VERB_HOLOCRON_FIRST);
```

(if BIGWIN's or SBRKCEIL's tail lands first, the line before is THEIR last line; the text below does not change) and
the added lines, with nothing after them (end of file):

```

// =================================================================================================
// PATHREPLACE (VUGF2 round 3) — a file's whole contents replaced as ONE kernel operation, as a FLAG of
// `SYS_PATH_WRITE`, not a new number.
//
//   request  [path_len u16][flags u16 = PATH_W_REPLACE][rsv u32 = 0][offset u64 = 0][path]   (no data)
//   body     SYS_PATH_WRITE's 3rd and 4th arguments: the caller's buffer and its length (0, 0 = an empty file)
//   return   0 = replaced on the native volume; PATH_REPLACE_PLAIN = replaced on a volume that keeps no
//            attributes, versions or transactions (FAT); or -errno (-ENOMEM over the caller's room,
//            -ENOSPC, -EACCES, -EISDIR, -EIO the read-back differed, -EINVAL)
//
// The kernel writes `<path>.new`, reads it back and swaps it in (`MountTable::put_file_atomic`) as the CALLER,
// under the gates its create and unlink ask; one replace at a time. PATH_W_REPLACE is alone (no other flag beside
// it). A kernel without it answers -EINVAL. Wire: `[pathreplace] path=<p> principal=<w> bytes=<n> volume=<v> -> <r>`.
// =================================================================================================

/// PATHREPLACE: `SYS_PATH_WRITE` flag — replace `path`'s whole contents with the body (see the block above).
pub const PATH_W_REPLACE: u16 = 1 << 5;
const _: () = assert!(PATH_W_REPLACE & (PATH_W_TRUNC | PATH_W_MKDIRS | PATH_W_UNLINK | PATH_R_LIST | PATH_W_RENAME) == 0);
/// PATHREPLACE: the answer when the volume keeps no attributes, versions or transactions (FAT).
pub const PATH_REPLACE_PLAIN: i64 = 1;

/// WINEDGE (VUGF2 round 3): the edge ceiling of `SYS_WIN_CREATE` (29) on both arches; the kernel's `FB_WIN_MAX_W/H`
/// read it. BIGWIN's verb carries surfaces past it.
pub const WIN_LEGACY_MAX_EDGE: u32 = 288;
```

20 added lines (one blank line first, which separates them from the line before). `1 << 5` is free among the path flags
(`TRUNC` 1<<0 :1299, `MKDIRS` 1<<1 :1300, `UNLINK` 1<<2 :1301, `R_LIST` 1<<3 :1730, `RENAME` 1<<4 :2605).

**Kernel shapes (K1), per file:** [R3c: SUPERSEDED by §C-K1]

- `fs/vfs.rs`, tail (beside RING3RENAME's body, :3770-3815): `static REPLACE_LOCK: crate::sync::Mutex<()>` (the prefs
  `SAVE_LOCK` type, prefs.rs:218) and `pub fn ring3_replace(mt, path, off, body, who) -> i64`: `off == 0`,
  `ring3_rename_path_ok(path)` (:3770) and `path.len() + 4 <= PATH_IO_PATH_MAX` else `-EINVAL`; `native` = the
  RING3RENAME volume test (:3782-3787); lock; `put_file_atomic(path, body, who)`; `Ok(_)` -> 0 when native else
  `PATH_REPLACE_PLAIN`, `Err(Backend("read-back"))` -> `-EIO`, other errors `attrsys::errno_of`; the wire line.
  **+20 lines** (comment block 6, code 14).
- `selfdiag.rs`, tail: `pub fn path_replace(inb, body, caller) -> i64` — `path_fulfil`'s header parse (:80-96),
  `path_ok`, data empty, `principal_for(path, caller)`, `resident_forget(path)`, `vfs::ring3_replace`. **+16 lines.**
- `arch/x86_64/syscall.rs`: in `sys_pathio` (selfdiag, :30050) after the copy-in (:30056-30058): **+4 lines** (when the
  write's flags word is `PATH_W_REPLACE`: take the body, call `selfdiag::path_replace`, release the charge); in
  `sys_pathwrite` (non-selfdiag, :30968) after `data` (:30990): **+4 lines** calling `vfs::ring3_replace` directly; its
  signature `fn sys_pathwrite(a0: u64, a1: u64)` -> `(a0, a1, a2, a3)` and the dispatch's `sys_pathwrite(a0, a1)` ->
  `sys_pathwrite(a0, a1, a2, a3)` on :2624 (**2 same-line changes**); a tail helper `replace_body(ptr, len)` (usermem
  ask, `alloc` the Vec, `copy_from_user`, commit; and its release): **+12 lines**.
- `arch/aarch64/syscall.rs`: in `sys_pathio` (:26091) after the copy-in (:26096-26098): **+4 lines**; a tail
  `replace_body` (aarch64's `copy_from_user(dst, src, n)` shape, :26097): **+12 lines**.

[R3c: re-estimated in §C-LINES] **K1 total: 72 added kernel lines (vfs.rs 20, selfdiag.rs 16, x86 syscall.rs 20, aarch64 syscall.rs 16) and 2
same-line changes (x86 syscall.rs), plus 20 una-abi lines.** An estimate of the executor's text, not a count of it.

**Ring 3 (S1): `vein_ring3::files::replace(f, path, body) -> Result<Replaced, i64>`** is ONE `SYS_PATH_WRITE` with
`PATH_W_REPLACE`: `Ok(Replaced::Native)` (0), `Ok(Replaced::Plain)` (`PATH_REPLACE_PLAIN`), `Err(errno)`. `Files::Open`
and `Files::None` answer `Err(ENOSYS)`. No `.new`, no read-back, no adopt-on-open, no probing, no attribute copy (the
kernel will carry rows when the S3 arc lands; today they are lost, above). `read_whole` keeps §R2.1's sizing (SYS_STAT,
one `try_reserve_exact`) and drops the adopt rule; `unlink` and `stat` stay.

**What the person is told** (the core's corner text, `Session::save`): [R3c: SUPERSEDED by §C-ABI's table]

| answer | corner |
|---|---|
| `Native` | `saved <name>` |
| `Plain` (FAT) | `saved <name> (FAT: no history, a cut during a save can lose it)` |
| `-ENOMEM` | `save: no room for <n> bytes` (usermem's line on the wire) |
| `-ENOSPC` | `save: the volume is full; <name> is unchanged` |
| `-EACCES` | `save: <name> cannot be written by you` |
| `-EIO` | `save: the written copy read back different; <name> is unchanged` |
| `-EINVAL` from a kernel without K1 | `save: this system cannot replace a file yet` |

## R3.2 The close bound pauses while the app's own sheet is up (K2) [R3c: WRONG as written (after Cancel the bound restarts and kills with edits unsaved); SUPERSEDED by §C-K2]

`appquit_bound_task` (x86 syscall.rs:30290-30310, `#[cfg(feature = "wc")]`) counts `waited` in 50 ms steps to
`CLOSE_REQ_BOUND_MS`. ONE same-line change, :30303:

```
before   waited += step;
after    waited = if crate::video::dialog::blocks_owner(owner) { 0 } else { waited + step }; // CLOSEHOLD (VUGF2 R3): the app's own sheet is up (dialog.rs:214): the bound does not count, and restarts when it closes
```

`dialog::blocks_owner(owner)` (video/dialog.rs:214-216) is true while the current dialog's owner is `owner`; the
dialog's owner is the wm key (dialog.rs:745: "x86 slot+1, aarch64 asid"), the key `app_quit_request(win, owner)`
spawns the task with. Force Quit does not pass through this task (`Action::ForceQuit` -> `force_quit(route)`,
video/sysmenu.rs:272-276), so it still ends the app at once [R3c: wrong: Force Quit posts the Activity window, it does not end the app at once; §C-K2]. Kernel lines: **1 same-line change**. F2 depends on K2
for §R2.11's dirty-close sheet; without it the sheet still shows, and the bound may kill first (§R2.7's row).

## R3.3 The test leg: login + unafs (supersedes §R2.9's staging)

Knobs: `UNAOS_LOGIN=1 UNAOS_LOGINST=1 UNAOS_UNAFS=1 UNAOS_VUGCADTYPIST=1 ./arroyo test <secs>` (`login` and `loginst`
arroyo:724, :730; `unafs` :2799). `loginst` seeds the project's test user into USERS.DAT at boot (arroyo:725-729). The
typist, after the two hold markers, types the shell's `login <name> <password>` (shell.rs:5329 -> `users::shell_verb`,
users.rs:1082-1094) with the loginst seed's pair, waits for the console's `logged in as` line (users.rs:1093), then
types `bg /apps/VUGCAD.ELF --selftest`. The pair is NOT written a second time: arroyo reads it out of the one line that
holds it (users.rs:3218, `boot2_login_entry`'s two byte-string arguments) with `awk`, and passes it to `qmp_type.py`;
the typist transcript `target/vugcad-typist.log` is the only place it is echoed (open point R3-4). A `bg` launched in
a session is stamped `user:<name>` (arroyo:712-716), so `SYS_WHOAMI` names the home and the save leg runs: PASS is
reachable.

**The marker check, made ONCE before C6** (no `UNAOS_WC`): run `UNAOS_LOGIN=1 UNAOS_LOGINST=1 UNAOS_UNAFS=1 ./arroyo
test 120` and read `target/serial.log` with awk: `awk 'index($0,"[crispy] theme=")'`, `awk 'index($0,":: zeolite:
resolver bound :53")'`, and the root mount line `awk 'index($0,"root mount / =")'` (it must name the native UnaFS
volume, or the save leg takes the `Plain` road). Then confirm the login marker reaches the serial log at all: `LC_ALL=C
grep -a -o -F 'logged in as' <the kernel artifact>` (compiled in) and one typed `login` in that boot, read with
`awk 'index($0,"logged in as")'` (the console line must be mirrored to serial for the typist to wait on it). If either
hold marker is WC-only, C6 holds on another line that this check shows printing; it does not add `UNAOS_WC`.

The legs are §R2.9's, with leg 6 now: `files::replace` (first save, `Native`), `read_whole`, byte-equal, volume; a
second save over it; read again; `files::unlink`; absent. `Plain` -> `save=plain` and the line is SKIP (the leg needs
the native root). Mutations unchanged.

## R3.4 The stack size: one link-time symbol

The recipes get ONE shell variable for the stack, used twice. aarch64 (on top of §R2.2's after-lines):

```
before   RUSTFLAGS="-C link-arg=-T${WORKSPACE_DIR}/crates/${crate}/${ld} -C link-arg=-z -C link-arg=max-page-size=0x1000 -C link-arg=-z -C link-arg=stack-size=0x40000" \
after    local stack=0x40000   # one number: the PT_GNU_STACK the loader reads and the symbol the program reads
after    RUSTFLAGS="-C link-arg=-T${WORKSPACE_DIR}/crates/${crate}/${ld} -C link-arg=-z -C link-arg=max-page-size=0x1000 -C link-arg=-z -C link-arg=stack-size=${stack} -C link-arg=--defsym=__una_stack_bytes=${stack}" \
```

and the same two lines in `build_user_xwin_x86` (§R2.2). The program reads `extern "C" { static __una_stack_bytes: u8; }`
as `core::ptr::addr_of!(__una_stack_bytes) as usize` (an absolute symbol's address IS its value). The other five
aarch64 programs gain an unreferenced absolute symbol; the stripped images are expected byte-equal (C4 compares them).

## R3.5 The window size (supersedes §R2.6's walk)

`Win::create(wish)`: `SYS_WIN_CREATE(wish.w, wish.h)`; on `-EINVAL`, ONCE `SYS_WIN_CREATE(min(wish.w, E), min(wish.h,
E))` with `E = una_abi::WIN_LEGACY_MAX_EDGE` (K3; ring 3 reads it from una-abi, which every ring-3 crate links). No
walk. When BIGWIN's verb lands (`SYS_WIN_CREATE2`, BIGWIN §3), `Win::create` asks it first and this fallback stays for
older kernels, at BIGWIN's sha.

K3's kernel side, six same-line changes, each `= 288;` -> `= una_abi::WIN_LEGACY_MAX_EDGE;`:
x86 memory.rs:538-539, aarch64 boot.rs:101-102, aarch64 mmu_tegra_el0.rs:200-201 (each currently `pub const
FB_WIN_MAX_W: u32 = 288;` / `..._H`). **Kernel lines: 6 same-line changes.**

`Win::geometry()` scans the info page's per-window rows `0x40 + r * 0x20` for `r` while the row lies inside the
page (4096 B, `FB_INFO_SIZE` memory.rs:501) and takes the row whose word 1 equals the id `SYS_WIN_CREATE` returned,
reading w, h, stride, surface offset (x86 syscall.rs:3306-3330). It does not test the magic: **the two arches write
different magics** — x86 `FB_MAGIC = 0x4E49_5755` (syscall.rs:3337) and aarch64 `FB_MAGIC = 0xFB01_0000`
(aarch64 syscall.rs:11809, written at :12373) — although x86's comment says they are the same; neither is in
una-abi. A finding for the kernel lane (open point R3-5); ring 3 keys on the id and a non-zero word 0.

## R3.6 VUGCAD is built only where it is staged (supersedes §R2.2's five call sites)

The builder stages `APPS/VUGCAD.ELF` from `target/VUGCAD-X86.ELF` when present (§R2.2's builder rows). [R3c: plus the stale-file removal, §C8] Two recipes
build it: **`test_x86_64`** (arroyo:5925; the QEMU image the selftest leg boots) and **`esp_x86`** (:10095; the x86
metal media). `launch_x86_64` (:4863), `vm_image` (:10156) and `fat_img` (:10207) do not; because the builder stages
whatever file is in `target/`, a VUGCAD-X86.ELF left by an earlier build would still ride into those images (open
point R3-6).

## R3.7 Unchanged, restated

- The attribute copy and its reserved-key filter are gone with the ring-3 swap.
- The VUGRENAME queue row, unchanged from §R2.11:

  > VUGRENAME — the crystal demo becomes a fixture image (e.g. `VUGDEMO.ELF`) and the typed name `vug` resolves to
  > `VUGCAD.ELF`. Kernel sites at 4a64b98b8: shell.rs:2965 (`vug` -> VUG.ELF), WINX-8 (x86 syscall.rs:19327-19450),
  > aarch64 `uvug_witness` (:10898) and BGRUN-ST (:10555, :10704), and the wm title tests (wm.rs:26836 and siblings);
  > arroyo `build_user_vug_*` and the builder's VUG rows (main.rs:1316-1325, :1643). Owner: the kernel lane; after F2's C4.

## R3.8 Kernel lines, all of them [R3c: SUPERSEDED by §C-LINES]

| commit | file | added | same-line |
|---|---|---|---|
| K1 | fs/vfs.rs | 20 | |
| K1 | selfdiag.rs | 16 | |
| K1 | arch/x86_64/syscall.rs | 20 | 2 (signature, dispatch :2624) |
| K1 | arch/aarch64/syscall.rs | 16 | |
| K2 | arch/x86_64/syscall.rs | | 1 (:30303) |
| K3 | arch/x86_64/memory.rs | | 2 (:538-539) |
| K3 | arch/aarch64/boot.rs | | 2 (:101-102) |
| K3 | arch/aarch64/mmu_tegra_el0.rs | | 2 (:200-201) |
| **total** | | **72** | **9** |

Plus una-abi: 20 lines (§R3.1), all appended. F2's own commits (S1-S3, C1-C6) add no kernel line.

## R3.9 Open points

- **R3-1.** K1 waits on SBRKCEIL step 1 (`usermem`); without it the body has no charge and no room rule.
- **R3-2.** The S3 arc's choice between `replace_fresh` (new id, one transaction, attributes passed in) and
  `replace_data` (same id and attributes, `keep_version`) for the native body; until it lands, the losses of §R3.1's
  table stand and the person's corner says only `saved`.
- **R3-3.** FAT: no transaction under `put_file_atomic`; a cut inside a FAT update is not "old or new". Told as such.
- **R3-4.** The typist reads the loginst pair from users.rs:3218 with awk (one source); its transcript echoes it. A
  staged fixture file (the AUTOLOCK `/system/fixtures/*.cred` pattern, arroyo AUTOLOCK3) would avoid both.
- **R3-5.** The per-window info-row magic differs by arch (x86 syscall.rs:3337 vs aarch64 :11809) and is unpublished.
- **R3-6.** The builder stages any VUGCAD-X86.ELF present in `target/`, so a stale one can ride into images whose
  recipe did not build it (the same holds for every app the builder copies).
- **R3-7.** Whether the hold markers print without WC and the console's `logged in as` reaches serial: the once-check
  of §R3.3 answers it before C6.
- Still open from round 2: R2-4 (undo memory factor), R2-6 (the Vug MIME's type object), R2-7 (D1 before C3), R2-8
  (aarch64 measures, moot), R2-9 (knob parity for `UNAOS_VUGCADTYPIST`), R2-10 (the wheel detent's value).

---

# ROUND 3 CONDITIONS (measurer + seat)

Round 3 (`992ca391e`) measured PASS with eight conditions. This section is the text to build from; where §R3.1, §R3.2,
§R3.3 or §R3.8 disagree they are marked `[R3c]` and this section wins. Seat decisions are marked **SEAT**. Line refs are
at `4a64b98b8` unless a ref names `exec-unafsreplace`.

## §C-K2 (C1) The close bound ends when the app asks

**Why R3.2 was wrong.** CLOSE_REQ has no decline (una-abi lib.rs:758-764). R3.2 reset `waited` to 0 while the sheet was
up; after Cancel the sheet goes down, the bound counts 3000 ms again and `wc_close_click` kills the app with its edits
unsaved. R3.2 also said Force Quit "ends the app at once"; it does not: Force Quit posts the Activity window
(sysmenu.rs:211-214, :272-276; activity.rs:421, :426-438).

**SEAT: once `dialog::blocks_owner(owner)` has been true during the bound, the bound is over for that close.** The task
clears the owner's APPQUIT_PENDING bit, prints `answer=asked` and returns without a kill. An app that never raises a
sheet is still killed at `CLOSE_REQ_BOUND_MS` (3000 ms), as today.

Exact change, x86 `syscall.rs`, `appquit_bound_task` (:30290-30310, cfg `wc`). Before (:30296-30304):

```rust
    while waited < una_abi::CLOSE_REQ_BOUND_MS {
        if appquit_pid(owner) != Some(pid) {
            APPQUIT_PENDING.fetch_and(!(1u64 << owner), Ordering::AcqRel);
            serial_println!("[sysmenu] quit owner={:#x} answer=closed after_ms={}", owner, waited);
            return;
        }
        crate::arch::sched::sleep_ms(step);
        waited += step;
    }
```

After (five lines added between the pid check and the sleep; nothing else moves):

```rust
    while waited < una_abi::CLOSE_REQ_BOUND_MS {
        if appquit_pid(owner) != Some(pid) {
            APPQUIT_PENDING.fetch_and(!(1u64 << owner), Ordering::AcqRel);
            serial_println!("[sysmenu] quit owner={:#x} answer=closed after_ms={}", owner, waited);
            return;
        }
        if crate::video::dialog::blocks_owner(owner) {
            APPQUIT_PENDING.fetch_and(!(1u64 << owner), Ordering::AcqRel);
            serial_println!("[sysmenu] quit owner={:#x} answer=asked after_ms={}", owner, waited);
            return;
        }
        crate::arch::sched::sleep_ms(step);
        waited += step;
    }
```

The sheet only has to be seen up once (one 50 ms poll); returning at once is the same as "has been true during the
bound" with no flag to carry. After the return the app owns its close: Save then exit, Don't Save then exit, or Cancel
and stay. A second click on the close box starts a new bound (APPQUIT_PENDING is clear).

[CORRECTED at build part 1, review condition 13] The title-bar CLOSE BOX of a ring-3 window does NOT go through this
bound: the router calls `wc_close_click` (x86 syscall.rs:7566-7569 -> :6430), which closes the owner's windows and
kills the process at once, with no CLOSE_REQ and no sheet. Only the close REQUESTS — Cmd-Q / File > Quit (sysmenu
`quit_app`), the dock tile's Quit, Close Window on an app's last window — post CLOSE_REQ and run the bound K2 changes.
So "a second click on the close box starts a new bound" above is wrong: a close-box click on a dirty Vug window loses
its edits today. QUEUE row CLOSEBOXASK owns the change. And K2 now asks `dialog::asks_owner` (the owner's `cur` OR
`pend`, review B1), not `blocks_owner` (`cur` only), so a sheet queued behind another app's dialog also holds the close.

**What the commit text says (the hazard, stated).** An app can now hold its close for as long as it keeps a sheet up,
or re-raises one on every close request. The system has one dialog at a time (dialog.rs:169, :197-209), so while that
app's sheet is up every other app's dialog is refused with `-16` (EBUSY). The way out is the Activity window: Force
Quit posts it (sysmenu.rs:211-214, :272-276; activity.rs:421, :426-438), and it stays reachable because a sheet blocks
only its owner's input (dialog.rs:214-216, :449-452); from there the person ends the app.

**K2 gate, legs.** (1) an app that ignores CLOSE_REQ: `answer=killed-after-ms=3000` (unchanged). (2) an app that exits:
`answer=closed`. (3) NEW: VUGCAD with unsaved edits, close click, its sheet rises, `answer=asked` is on serial, the
typist presses Cancel, and 4 s later the pid is still in the process table (`ps` line read with awk) and no
`answer=killed` line for that owner exists. All on x86 with `UNAOS_WC=1` (the run shows `wc` in the features banner).

## §C-K1 (C2, C4, C5, C6) The replace, as amended

**(a) Order.** K1 lands after `exec-unafsreplace` merges (replace_fresh fs.rs:3553, replace_data fs.rs:3431,
`Replaced` fs.rs:1132, `standing` fs.rs:1705, `resolve_doubt` fs.rs:1745, `CommitStats::versions_dropped` fs.rs:373,
kernel `with_unafs` unafs.rs:895, `request_mount_discard` unafs.rs:996, all on `exec-unafsreplace`) and after SBRKCEIL's
usermem step (ask/commit/release, `Pool::Heap`, `What::Write`).

**vfs: one new fn `put_file_replace(path, body, who) -> i64`** (beside `put_file_atomic`, vfs.rs:4038-4060).

Native volume:

```text
with_unafs(|fs| {                                   // autocommit hold, NOT with_unafs_write
    before = fs.commit_stats().versions_dropped
    r = match fs.resolve_path(abs) {
        Ok(id) => { native_write_authz(fs, id, who)?            // on the FILE, as NativeBackend::write (vfs.rs:1895-1898)
                    if is_dir(id) -> -EISDIR
                    fs.replace_data(id, body, true) }           // keep_version = true
        Err(NotFound) => { parent = resolve(dir); authz on parent as create does (vfs.rs:1873-1881)
                    fs.replace_fresh(parent, leaf, Owner{who}, body) }   // owner row by create's rule
    }
    if let Replaced::Unknown { doubt, .. } = &r { r' = fs.resolve_doubt(doubt) }   // once, inside this hold
    if fs.standing() != Standing::Settled { request_mount_discard() }               // never force_remount
    n = fs.commit_stats().versions_dropped - before
    answer:
      Landed, or Unknown resolved Landed      -> (n << 1)                  bit 0 clear
      NotLanded{cause}, or resolved NotLanded -> -errno(cause), wire `dropped=<n>` when n > 0
      Unknown that survives the resolve       -> PATH_REPLACE_IN_DOUBT
      Staged / RunAgain                       -> not answers of an autocommit, non-split call: -EIO with
                                                 wire `unexpected=<arm>` (open point 2)
})
```

`errno(cause)`: no room -> `-ENOSPC`; denied -> `-EACCES`; a device cause -> `-EIO`; MustRemount (standing was not
Settled when the hold began) -> `-EBUSY`. FOR-S3 §4 and §5 on `exec-unafsreplace` govern the standing handling; the hold
never calls `force_remount`.

**(e) FAT and every non-native backend:** `put_file_atomic` as today, answering `PATH_REPLACE_PLAIN` (1) when it
returns Ok; its read-back mismatch answers `-EIO`.

**(C5) REPLACE_LOCK.** Dropped on native: the MOUNT lock and the one transaction already serialize two saves. Kept for
FAT only, as `REPLACE_LOCK.try_lock()`; a held lock answers `-EBUSY` ("another save is in progress"), it never waits.

**(f) selfdiag shape.** `path_fulfil` (selfdiag.rs:80-135) gains the PATH_W_REPLACE arm beside RENAME's (:133) and
passes the CALLER as RING3RENAME does (selfdiag.rs:140): `put_file_replace(path, body, caller)`. Not `principal_for`.
[R3c: R3.1's selfdiag shape said principal_for.]

**(C6) The body's memory.** The kernel copy is fallible: `Vec::try_reserve_exact(len)`, failure `-ENOMEM`, before any
usermem charge is committed. The usermem charge is not a constant [R3c: R3.1's 65,536 is gone] but a formula over the
working set of `replace_data`:

```text
kernel_extra(len, old_len, bs) = len                          // the body copy
                               + 8 * ceil(old_len / bs)       // file_block_map, 8 B per old block (fs.rs:3519)
                               + 8 * ceil(len / bs)           // the new block list
                               + E(old_len, bs)               // extents + the version hold, from the K1 gate
```

`bs` is the volume's block size from its superblock. `E` starts as the per-extent size times the number of extents of
the old file plus one version record; the K1 gate measures the heap high-water across a save (C6 save and a body at the
room's limit) and FAILS if the measured rise exceeds `kernel_extra` for that save. The formula is checked, not tuned to
pass: a FAIL changes the formula's term, with the measurement cited.

**(C4) The IRQ-masked hold — the hazard, stated.** The whole body is written inside one MOUNT hold with interrupts
masked (fs/unafs.rs:5357-5365 on `exec-unafsreplace`), of any size up to the caller's room. A ring-3 path write today
moves 32 KiB per call, so its masked spans are short; K1's span grows with the file. **SEAT:** no size bound is invented
now. The K1 gate records the `[hidstall]` masked span for (i) the C6 save and (ii) a body at the room's limit, read
with `awk 'index($0,"[hidstall]")'`, and the numbers go in the evidence with the sha. A row is queued on the UnaFS line:
"write a replace's data blocks outside the masked hold; keep only the tree commit inside it" (§C-QUEUE).

**(C7) Test leg 6 and K1.** Without K1, leg 6 (save) gets `-EINVAL` and is a named SKIP `no-K1`. With K1 in, `-EINVAL`
and `PATH_REPLACE_IN_DOUBT` are FAIL; only `PATH_REPLACE_PLAIN` (the volume is FAT) is a SKIP. The typist transcript
lives under `target/` and is never copied into `docs/dev/evidence`; the evidence holds the awk-read serial lines only.

## §C-ABI (C3) The return encoding and the final una-abi block

**The final GUARDED block** — appended after una-abi lib.rs:3659 (the `BUS_VERB_R3PREF_UNSET` assert; file 3659 lines
at `4a64b98b8`). Nothing existing changes. [R3c: replaces R3.1's block.]

```rust
// PATHREPLACE (VUGF2) — replace one file's contents in one step: a flag of SYS_PATH_WRITE.
//   request  [path_len u16][flags u16 = PATH_W_REPLACE][rsv u32 = 0][offset u64 = 0][path]   (no data in the request)
//   body     SYS_PATH_WRITE's 3rd and 4th arguments (pointer, length): the whole new contents
//   return   >= 0  saved. bit 0 = PATH_REPLACE_PLAIN: the volume keeps no versions (a plain atomic replace).
//                  bits 1.. = N, the oldest kept versions removed to make room (CommitStats::versions_dropped
//                  across the call); the app says "the oldest N kept versions were removed to make room".
//            PATH_REPLACE_IN_DOUBT  the save's commit could not be settled: the file may hold the old contents or the
//                  new; the app says "<name> may or may not be on the disk", never "unchanged".
//            any other negative errno: NOT saved and the file is unchanged (-ENOMEM, -ENOSPC, -EACCES, -EISDIR,
//                  -EBUSY, -EIO, -EINVAL; -EINVAL for a valid path means the kernel has no PATH_W_REPLACE).
pub const PATH_W_REPLACE: u16 = 1 << 5;
const _: () = assert!(PATH_W_REPLACE & (PATH_W_TRUNC | PATH_W_MKDIRS | PATH_W_UNLINK | PATH_R_LIST | PATH_W_RENAME) == 0);
pub const PATH_REPLACE_PLAIN: i64 = 1;
pub const PATH_REPLACE_IN_DOUBT: i64 = EINPROGRESS;
const _: () = assert!(PATH_REPLACE_IN_DOUBT < 0 && PATH_REPLACE_PLAIN == 1);
pub const WIN_LEGACY_MAX_EDGE: u32 = 288;
```

Added: 13 comment lines, 6 item lines. `EINPROGRESS` is una-abi's existing `-115` (lib.rs:703 on `exec-unafsreplace`;
at `4a64b98b8` the builder confirms its line when K1 lands — open point 1).

**S1's table (the core's corner text, `Session::save`), every answer, the sentence on screen.** Before calling, S1
checks the path by `path_ok`'s rule; a path that fails it is never sent (the app says "Not saved: <name> is not a valid
file name."). So a `-EINVAL` that comes back means "no K1". [R3c: replaces R3.1's table.]

| answer | sentence on screen |
|---|---|
| `r >= 0`, bit 0 clear, N = 0 | "Saved <name>." |
| `r >= 0`, bit 0 clear, N > 0 | "Saved <name>. The oldest N kept versions were removed to make room." |
| `r >= 0`, bit 0 set | "Saved <name>. This disk keeps no earlier versions." |
| `PATH_REPLACE_IN_DOUBT` | "<name> may or may not be on the disk. Save again when the disk is back." |
| `-ENOMEM` | "Not saved: not enough memory for this save. <name> is unchanged." |
| `-ENOSPC` | "Not saved: the disk is full. <name> is unchanged." |
| `-EACCES` | "Not saved: you may not change <name>. It is unchanged." |
| `-EISDIR` | "Not saved: <name> is a folder." |
| `-EBUSY` | "Not saved: another save is in progress. <name> is unchanged." |
| `-EIO` | "<name> could not be written. It is unchanged." [SEAT, build part 1: the seat's wording, as built in vein_ring3 files.rs `save_sentence`; it replaces "Not saved: the disk did not take the write. <name> is unchanged."] |
| `-EINVAL` | "This system cannot save yet. <name> is unchanged." |
| `-ENOSYS` | "This system cannot save files from apps. <name> is unchanged." (aarch64 without selfdiag, syscall.rs:26837-26840) |
| any other `< 0` | "Not saved (error <n>). <name> is unchanged." |

The bits-1.. decode is `(r >> 1)` as a count; bit 0 and N are independent (a FAT save always has N = 0).

**Wire line (kernel serial, one per call):** `[pathreplace] who=<id> plain=<0|1> dropped=<n> answer=<r>`; a NotLanded
with drops prints `dropped=<n>` with the negative answer; Staged/RunAgain print `unexpected=<arm>`.

## §C8 Stale VUGCAD-X86.ELF

**SEAT: remove, not build in all five recipes.** `launch_x86_64` (builder main.rs:4863), `vm_image` (:10156) and
`fat_img` (:10207) each gain one line at their head: remove `target/VUGCAD-X86.ELF` if present (ignore NotFound). The
exists-gated staging (main.rs:1533-1542) then stages VUGCAD only from `test_x86_64` (:5925) and `esp_x86` (:10095),
which build it in the same run. 3 builder lines. [R3c: R3.3's two-recipes text gains this.]

## §C-QUEUE Rows to add (text for `docs/dev/QUEUE.md`, written by the seat)

1. **INFOROWMAGIC** (shared). The window info row has two magics: x86 `FB_MAGIC = 0x4E49_5755` (syscall.rs:3337,
   its comment says it matches aarch64; it does not), aarch64 `FB_MAGIC = 0xFB01_0000` (syscall.rs:11809, written at
   :12373). Word 5 differs too: x86 writes the mapping size (`pages * 4096`, syscall.rs:3306-3330), aarch64 its own
   meaning. Publish ONE magic and ONE word-5 meaning in una-abi; both arches write that; any reader checks the una-abi
   const. Enforcer: a const assert in una-abi plus one reader in a shared core.
2. **UNAFSHOLDSPAN** (UnaFS line). A replace writes its data blocks inside the IRQ-masked MOUNT hold
   (fs/unafs.rs:5357-5365 on `exec-unafsreplace`), so the masked span grows with the file (K1, §C-K1 C4). Write the data
   blocks outside the hold; keep only the tree commit inside. Evidence: K1's `[hidstall]` spans at the C6 save and at
   the room's limit.

## §C-LINES Kernel lines, re-estimated (C2g) [R3c: replaces R3.8]

| item | file | added | same-line |
|---|---|---|---|
| K1 `put_file_replace` native arm (hold, authz both cases, replace_data / replace_fresh, in-hold resolve, standing, delta, answer map) | fs/vfs.rs | 38 | 0 |
| K1 FAT arm (try_lock, put_file_atomic, PLAIN) | fs/vfs.rs | 7 | 0 |
| K1 errno map + wire line | fs/vfs.rs | 10 | 0 |
| K1 selfdiag arm (caller) | selfdiag.rs | 12 | 1 |
| K1 x86 `sys_pathwrite` (flag, fallible Vec, usermem ask/commit/release, kernel_extra) | x86 syscall.rs | 24 | 2 |
| K1 aarch64 `sys_pathio` (same) | aarch64 syscall.rs | 20 | 1 |
| K2 asked-return | x86 syscall.rs | 5 | 0 |
| K3 legacy edge | 3 files | 0 | 6 |
| **kernel total** | | **116 added** | **10 same-line** |

K1 alone is 111 added, 4 same-line (was 72 + 9 in R3.8; the rise is C2's two authz paths, C2d's in-hold settle, C6's
fallible copy and formula, and the answer map). Builder (not kernel): 3 lines for C8. R142: K1, K2 and K3 are kernel
lines; each needs the seat's yes before it is built.

## BUILD SPLIT

**(1) Buildable now, on `4a64b98b8`, with no prerequisite:**

- **K2** (§C-K2) — 5 kernel lines; its gate's legs 1-3.
- **K3** — `WIN_LEGACY_MAX_EDGE` in una-abi and the six same-line kernel consts.
- **una-abi** — the §C-ABI block as written (the K1 consts are inert until K1 answers them; publishing them first lets
  S1 compile against the final encoding).
- **S2** (memory from the break) and **S3** (window/idle wake) as in R3.
- **C1** face decisions (vugface_core `View<()>`, UnaOS face) and **C3** the `vugcad` bin in user-vug (see D1 below).
- **C4** builder: VUGCAD-X86.ELF built in `test_x86_64` and `esp_x86`, removed at the head of `launch_x86_64`,
  `vm_image`, `fat_img` (§C8).
- **S1** written against the FINAL return encoding (§C-ABI). Until K1 lands every save answers `-EINVAL` and the corner
  says "This system cannot save yet. <name> is unchanged."; the day K1 lands it saves with no S1 change.
- **Test:** the C6 leg (`UNAOS_LOGIN=1 UNAOS_LOGINST=1 UNAOS_UNAFS=1 UNAOS_VUGCADTYPIST=1 ./arroyo test <secs>`)
  with leg 6 a named SKIP `no-K1` (it must see `-EINVAL` and the "cannot save yet" line, else FAIL), plus K2's
  gate (leg 3: sheet, Cancel, alive 4 s later).

**(2) K1, with its prerequisites:**

- `exec-unafsreplace` merged (replace_fresh, replace_data, `Replaced`, `standing`, `resolve_doubt`,
  `versions_dropped`, `request_mount_discard`).
- SBRKCEIL usermem step (ask/commit/release) merged.
- Then K1 (§C-K1, 111 added kernel lines, seat's yes under R142), and its gate: leg 6 live (PLAIN is the only SKIP),
  heap high-water vs `kernel_extra`, `[hidstall]` spans at the C6 save and at the room's limit, the wire line for each
  answer the gate can raise.

**D1 (KEYNAMECORE) and C3.** D1 blocks C3's key path only: without a published key-name core the CAD app would decode
key codes itself, a second copy of behaviour that belongs in one core (R108). **Decision in this design:** C3 lands
WITHOUT D1 with pointer, ACTION, RESIZE, the menu and the close sheet; text entry and key shortcuts stay off and the
`vugcad` window answers a key with nothing (no local decode table). When D1 lands, C3 gains keys by calling it. The
C6 test's typist legs that type are SKIP `no-D1` until then; the pointer and menu legs run.
[CLOSED 2026-12-15: keyname_core (KEYNAMECORE, SR1399, from 6ac00389a) is on `exec-vugf2`; the `vugcad` key path
calls `keyname_core::ring_key` (Char with no modifier, Named by its GTK name, chords dropped) and the selftest's key
leg reads `keys=ok(...)`; not run on any build.]

## Open points

1. `EINPROGRESS` at `4a64b98b8`: found at lib.rs:703 on `exec-unafsreplace`; the builder checks it exists on the base
   it builds from (if absent, the block adds it, and the count above grows by one line).
2. `Staged` / `RunAgain` from an autocommit, non-split call: mapped to `-EIO` with `unexpected=<arm>`. C3 listed
   `-EIO` as "FAT read-back only"; native NotLanded with a device cause also answers `-EIO` here. Seat: keep `-EIO`
   for both, or give native device failures their own errno.
3. `E(old_len, bs)` in `kernel_extra` has a starting shape, not a number; the K1 gate's heap measurement sets it.
4. MustRemount at the hold's start answers `-EBUSY` ("another save is in progress") — the sentence is not quite true
   for a volume awaiting remount. Seat: keep, or a separate errno and sentence ("the disk is being checked").
5. K2's `answer=asked` lets an app hold its close indefinitely (stated in §C-K2); the only way out is Force Quit's
   Activity window. No timer is added.
6. D1 decision above (C3 without keys) is this design's; the seat may instead hold C3 until D1.
