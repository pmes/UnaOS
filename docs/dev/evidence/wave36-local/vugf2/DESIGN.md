# VUGF2 — DESIGN: user-vug links vugface_core and becomes the UnaOS-native CAD app (task F2)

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
  vessels/vug-view Viewer::open_doc + GROUND_MM  vessels/vug-view/src/lib.rs:223-236 / :205  -> MOVED into vugface_core (C1)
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
`pinlo`, `pinhi`, `kvug` (Cargo.toml:58-74) make four images per arch: VUG / VUGC / VUGX / VUGK. Profile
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
| `Cargo.toml` | `[[bin]] name = "vugcad" path = "src/cad/main.rs" required-features = ["cad"]`; `cad = ["dep:vugface_core", "dep:doc_core", "dep:vein_ring3"]`; the three as optional path deps with `default-features = false` (vein_ring3 without `tls`); `[profile.release.package."*"] opt-level = "s"` for the cores (the root package keeps `"z"`, so the crystal's cliff is untouched; una-abi is const-only and is the crystal's only dependency) |
| `Cargo.lock` | gains the closure of section 5 (20 path packages + `libm 0.2.16`, the root workspace's version) |
| `.cargo/config.toml` | `build-std = ["core", "compiler_builtins", "alloc"]` (user-una's line). The crystal links no `alloc`; the guard is a byte compare of the four crystal images before and after (section 6) |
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
Result<Model, String>` (the body of vug-view lib.rs:223-236: the ground quad of `GROUND_MM`, `journal.load`, face and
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
| close request | `INPUT_EV_CLOSE_REQ` (10, lib.rs:762); WM kills `CLOSE_REQ_BOUND_MS` = 3000 ms later (lib.rs:764) | x86 syscall.rs:30278 |

Size limit: 288 x 288 on both arches: x86 `FB_WIN_MAX_W/H` unaos/crates/kernel/src/arch/x86_64/memory.rs:538-539
(checked at syscall.rs:3573), aarch64 `boot.rs:101-102` and `mmu_tegra_el0.rs:200-201`. A larger request is -EINVAL.
The cap is not published in una-abi; five apps mirror it as a literal (user-una main.rs:11 comment, user-midden :115,
user-aether :112, user-lumen :183, user-stria :81). F2 asks for the cap and takes the info page's geometry; the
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
| `INPUT_EV_KEY_DOWN` (1) | byte | the f2-ring-keys.txt map (docs/dev/evidence/wave36-seat/vugfacecore/f2-ring-keys.txt): 0x20..=0x7E the one char (`h 0 1 3 7 p l c a e o d f F t u U ?` and typed values), 0x1B "Escape", 0x0A/0x0D "Return", 0x08 "BackSpace", 0x7F "Delete", 0x1D/0x1C "Left"/"Right", 0x1F/0x1E "Up"/"Down"; 0x01..=0x1A dropped (no Vug Ctrl road) |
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
(ring3.md §7). So a ring-3 save today is truncate-then-write: a failure mid-write leaves a short file. F2 does not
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
7. Atomic whole-file replace (section 2.6).
8. The `.vug` file type (section 2.8).
9. A `lib=` machine library beside a part: the host's `doc_host::DirLib` is std; ring 3 has no `doc_core::Lib`, so `read` (NoLib, lex.rs:1334) refuses such a part by name.
10. Single allocations over 8 MiB: the ring-3 heap's largest class is 2^23 (heap.rs:23); a larger layout returns null. This one is a shared ring-3 core, not the kernel; C2 serves it.

## 3. Rendering

The face's output is a finished RGBA frame, not a display list: `raster::render` (raster.rs:111) runs the existing
software rasteriser over the shown model's f32 buffers (back-face cull, edge-function fill with a perspective 1/z
buffer, flat shading from palette_core colours, the ground grid, the axis triad), then `View::overlay` paints the
sketch, edge tool, journal panel, corner line and help in the bitmap font (view.rs:279-285). No new rasteriser: this
is the one both faces run (LEDGER SR1326-SR1327). The app's per-redraw path is:

1. drain the ring (bounded per pass, as user-vug's `MAX_DRAIN_PER_FRAME`), each event through `View::input`, OR the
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

with C = H_win (holds while the kernel heap in use is under 143,138,816 B), the image at its 4 MiB estimate, the
pocket at 288 x 288 as the face. The app computes the same formula at run time from H_win and `HEAP.usage()`.
Study::budget (aarch64) = floor((min(H_win, A) - face - R) / 2) with A the free kernel heap at launch: UNMEASURED,
and strictly below 50,331,648 - 2 x image; it must also leave the kernel its own heap (no ceiling protects it).

A refused allocation, per arch:

| where | aarch64 | x86 |
|---|---|---|
| a layout over the largest class | `class_of` gives None, null (heap.rs:78, :147) -> `handle_alloc_error` -> panic | same |
| `SYS_SBRK` past the window | -ENOMEM (xwin.rs:390-392) -> null (heap.rs:40) -> panic | -ENOMEM (memory.rs:4381-4384) -> null -> panic |
| kernel heap out of frames | -ENOMEM, pages unwound (xwin.rs:399-405) -> null -> panic | TERMINATED: `xwin_oom(.., "heap-frames")` (memory.rs:4399) |
| past the slot ceiling inside the window | no ceiling | TERMINATED: `xwin_oom(.., "ceiling")` (memory.rs:4375): `[task] oom slot= heap_kb= ceiling_kb= reason=ceiling`, toast `<name> stopped: oom:<kb>` (BP-ring3-15) |

The app's two layers:

1. Pre-flight (keeps the session): before an allocation whose size the app knows, it compares against
   `H_win - HEAP.usage().0` and refuses by name on the corner line (`Journal::disk = Some(Err(..))`), the document
   untouched: a resize (12 x w x h), a file read (its size), a save (the text's size).
2. The panic path (ends the session, named, no fault): no_std's default alloc error handler panics with
   "memory allocation of N bytes failed"; the app's `#[panic_handler]` (panic = abort) frees a 64 KiB block it took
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
| C2 | vein_ring3 heap: `MAX_SHIFT` from `una_abi::USER_WINDOW_BYTES` (26) instead of 23 | vein_ring3/src/heap.rs (+1 test: a 16 MiB layout served from an arena) | `cargo test -p vein_ring3`; `./arroyo check` (Lumen, Una, Midden, Stria, Aether link this heap: announced by file) |
| C3 | user-vug: the `vugcad` bin behind feature `cad`, deps, lock, build-std alloc, the two ELF-window link scripts, `res/` | unaos/crates/user-vug/** (main.rs untouched), arroyo USER_CHECK_MATRIX (two rows; the row format gains a feature field, e.g. `user-vug+cad`, parsed into `--features cad`) | `./arroyo check`; the four crystal images byte-equal to their pre-C3 builds on both arches (the `"z"` cliff guard) |
| C4 | arroyo: build and stage VUGCAD.ELF (x86: the build_user_una_x86 shape + `user_elf_window_check` + `una_res_stamp`; aarch64: `build_user_xwin_aarch64 user-vug VUGCAD "Vug CAD" --features cad --bin vugcad`) | unaos/arroyo | the builders print the window fit line; aarch64 build only |
| C5 | the `.vug` type: MIME, `sniff_magic` row (`vug-doc version=`), EXT_TABLE row, TYPE_FACTS row; `res/app.res` doctypes | unaos/libs/sys/type_core/src/lib.rs, unaos/libs/sys/type_registry_core/src/lib.rs, user-vug/res/app.res | `cargo test -p type_core -p type_registry_core`; held until open point 5 is answered |
| C6 | the typist leg, its spec pin, docs: vug.md VUG-FACE-1 F2 clause, ring3.md §4 row, cad README line, LEDGER row | unaos/arroyo, the x86 spec, docs | the named test below |

THE NAMED TEST: `vugcad --selftest`, run by the shell's generic `run` verb (unaos/crates/kernel/src/shell.rs:5490 ->
`run_program` :6604, argv `[path, "--selftest"]` -> x86 `run_user_image_argv` syscall.rs:16884, 5 s bound), typed by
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

1. The CAD image's name. VUG.ELF stays the crystal (section 1). `VUGCAD.ELF` makes the typed name `vugcad`; a
   person's typed name is the glass (R82), so the seat routes it.
2. Tab: the HID table types 0x09 (unaos/crates/kernel/src/drivers/xhci/mod.rs:101), but f2-ring-keys.txt (read at
   ebd115433) records no ring byte for it and mod.rs:236 names Tab as WC focus; whether a WC window receives a bare
   Tab was not settled from the code. Vug's Tab roads (fix card, proposal choice) are host photo roads with no UnaOS row.
3. The aarch64 free kernel heap at the desktop (no record found), hence the aarch64 heap and Study::budget figures;
   and a real-model case in vugface_core tests/heap.rs (an STL of known T) to replace the per-triangle estimate.
4. The 288 x 288 cap is mirrored, not published (user-midden main.rs:115, user-aether :112, user-lumen :183, user-stria :81, user-una's header :11): a `FB_WIN_MAX_W/H` const in una-abi (BP-ring3-1's kind) would
   let the six apps read one number; making the kernel read it too is a kernel line, not in F2.
5. Save is truncate-then-write until wholefile_core's replace rule (SAFE-SAVE S2..S7) exists and folds onto this
   line; READSIDE's `files::read_whole` also lives only on exec-readside.
6. Whether C5's type_core / type_registry_core rows count against the kernel-growth gate (both crates link into the
   kernel image; no kernel source line changes). Held separate for that answer.
7. A missing argv[1] path as a new document targeted at it, and a dirty document when OPEN_ARG arrives (no host
   face rule exists for either; if wanted, they belong in the core beside `open_doc`).
8. Whether the typist leg's QEMU image has a session home with a writable volume (SYS_WHOAMI / PATH_WRITE); without
   one the selftest is SKIP, and the leg needs a login or a staged home to reach PASS. Also whether the knob-parity
   gate (`./arroyo gates` row image-line) accepts an arroyo-only typist knob.
9. CLOSE_REQ with a dirty document: the WM kills at 3000 ms (una-abi lib.rs:764); a save on close, or a DIALOG2
   alert (verb 20) asking, is a face decision not in the core.
10. Whether `SYS_INPUT_WAIT` returns for a mailbox frame (OPEN_ARG) or only for input; if only input, the idle park
   needs a bounded wait to see OPEN_ARG.
11. `WHEEL_DETENT_DY`'s value (the host's dy is a pixel scroll; one HID detent has no host equivalent); and the
   default preset on UnaOS while no modifier reaches ring 3 (Una cannot pan; Onshape can).
12. The dirty mark: the host shows `*` in the title (vug-view lib.rs:263-266); a ring-3 program-set title was not
   found in this read.
13. The 5 s `run` bound on QEMU x86 for open + render + save: host time for these is milliseconds; QEMU time unmeasured.
