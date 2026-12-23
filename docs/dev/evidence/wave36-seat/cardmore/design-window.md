# cardmore design 3: BROWSER-CARD-WINDOW

## What was measured (tree at b5076427b, this container, 2026-12-23)
1. Who deprecated the GTK workspace, and why: not on record. The only words are the comment at `libs/quartzite/src/spline.rs:105` and the four commented-out lines `platforms/gtk/mod.rs:349-352`; both are in the import commit 19a45a86d, where git's history begins. No ruling and no ledger row deprecates it. R104 (Peter) says the GTK code stays.
2. What window on Linux is meant to show Matrix's list: Lumen's. With `--features gtk` its workspace is an empty box (spline.rs:105). With `--features qt` it is `NexusPanel.qml:125` over `vein_bridge.rs:441`.
3. Does it build here: Qt 6.4.2 IS installed now (apt log, 2026-12-17), so live-browser.md is out of date on that. `cargo build -p lumen --features qt` FAILS, 6 errors: `gneiss_pal::Event` is gone (vein_bridge.rs:22, window.rs:22), `NativeWindow` is not defined for qt (window.rs:21, spline.rs:9, lib.rs:142), `HistoryItem.sender` is gone (vein_bridge.rs:529). So NO Linux window shows Matrix's list today, on this seat or any other.
4. What does run here: a Quartzite tetra vessel. `stria-view --features gtk`, unmodified, builds and opens its GTK 4.14 window under Xvfb with no network (stria-window.png). Its picture is one `TetraNode::Surface`: pixels in, pointer and keys out (R108's pane contract).

## Design: Matrix's own window on that road
ALIGN: (a) Matrix = Files, CODEX:35; R140 "should integrate with the file browser and be fully interactive". (b) BP-shape-2 / BP-handlers-4 / R104: which of the two views is on screen, what a key or a click does in the list, and the painted frame are `usage_core`'s (new small module `window.rs`, no_std): callers matrix's host face and UNA.ELF's tree pane (owed BROWSER-CARD-UNA). Outside the core: the bus messages to `Input`, the walk's thread, the font, the vessel: platform arms. (c) kept: BP-shape-2, -10, BP-handlers-2, -4; R108. No deprecated line revived, no Quartzite edit, no new outside crate.

1. `usage_core::window::Window`: holds the list (a `Pane`) or the by-size `Face`, one on screen. List: click or Up / Down selects, Enter or a double click opens a folder, Backspace goes up, `u` shows the folder by size. By size: the face's own keys, `r` shows the item in the list (exists: `Effect::Reveal`), `u` or Esc at the top goes back to the row it came from. It asks (`Want::{Open, Up, BySize, Reveal}`), the host performs with `Finder::list` / `Finder::reveal`. `paint` = `paint_list` + the card, or `face::paint`: the painters that exist.
2. `UsageView::of_model`: the by-size view from the browser's OWN walk (its `Usage`), not a second walk. Pressed before the walk is done: the list stays, a line says it is still counting, and the view opens when it is.
3. matrix `face.rs`: `FinderFace::on(&SMessage)`, `frame()`, `serve(bus)`: stria `nle_face::serve`'s shape, a 16 ms clock only while something is pending.
4. `vessels/matrix-view` (new member, main.rs about 120 lines): one Surface, `Backend::new_tetra_vessel`; `matrix-view <folder>`.
NOT wired: Delete. The by-size view's Trash ask is answered in the window with the Finder's own refusal in words; nothing is removed.

Tests: core, both ways and back by pointer and by keys, the selection kept; host, the same through SMessage over a made tree; and the real window under Xvfb, pointer moved by XTest, pictures for Peter: a picture's card, a folder's, `u`, `r`, back.
Known and left: the GTK Surface says nothing when the pointer leaves the window, so a card stays until it comes back, and sends no resize (NLE2-GTKRESIZE, on record): both are Quartzite's, owed SURFACE-LEAVE.
