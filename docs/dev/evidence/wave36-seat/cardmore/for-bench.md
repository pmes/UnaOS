# For the bench, from the file window (SR1829)

Read at b5076427b, in the cloud container, 2026-12-23. The first two are facts for the bench to rule on; nothing was changed there.

1. **Lumen's Qt face does not compile.** `cargo build -p lumen --features qt` with Qt 6.4.2 installed stops in quartzite with 6 errors:

   | where | what |
   |---|---|
   | libs/quartzite/src/platforms/qt/vein_bridge.rs:22, libs/quartzite/src/platforms/qt/window.rs:22 | `gneiss_pal::Event` is not there any more (the compiler offers `crate::Event`) |
   | libs/quartzite/src/platforms/qt/window.rs:21, libs/quartzite/src/spline.rs:9, libs/quartzite/src/lib.rs:142 | `NativeWindow` is not defined in a Qt build |
   | libs/quartzite/src/platforms/qt/vein_bridge.rs:529 | `HistoryItem` has no field `sender` |

   It is the only Linux window meant to show Matrix's list (NexusPanel.qml:125-141), so none does. More errors may stand behind these six.
2. **"GTK workspace is deprecated" has no source.** The words are a comment at libs/quartzite/src/spline.rs:105, beside an empty box; libs/quartzite/src/platforms/gtk/mod.rs:349-352 comment the modules out. Both stand in 19a45a86d (2026-09-24), where git's history begins, so who wrote them and why cannot be read. No ruling and no ledger row says it, and R104 says the GTK code stays.
3. **The UnaOS face of the file window** (BROWSER-CARD-UNA): link `usage_core` and give `usage_core::window::Files` to one `Window`. Its one call a frame is `Window::frame(files, previews)`; `Window::input` takes the pointer, the keys and the clock, `Window::paint` gives the pixels. The keys, the clicks and the way between the two views are in it already. `matrix::face` is the example: its `Disk` answers `Files` in about 50 lines.
4. **A Surface should say when the pointer leaves it** (SURFACE-LEAVE, owed in quartzite): libs/quartzite/src/platforms/gtk/image_view.rs:53-58 connects the motion only. `Window::left` is what to call. Until then a card goes after 10 seconds without a movement or news.
5. **The `deps` gate says 37 where 36 was expected, and no change of ours did it.** The 37th is `thiserror`: 2.0.23 is out, the locks hold 2.0.21 (handlers/aether and unaos/libs/fs/unafs). The gate reads the list of releases once a day for each worktree, so worktrees whose copy is older still say 36; 1374a1ccd and ea0e62824 both say 37 today, with the same list. `cargo update -p thiserror` in the root's lock, and in each lock under unaos/ that holds it, cures it.

   What was contacted to find this: `./arroyo gates` runs that audit, and it asks `https://index.crates.io/` for each of its 91 crate names when
   its copy is a day old. Besides the gate's own run, the audit was run twice more by hand in two copies of the tree without that cache
   (1374a1ccd and ea0e62824), so it asked again, at most 91 names each time. Nothing else was contacted and no crate was fetched. The
   locks are not moved here: that is the bench's to do.
6. **Sizes** (SR1830, the seat's walls.py, comments out): demux_core 482,453 before and 482,636 after, one new field on `heif::Item`,
   `max_cll`; icc_core 55,210 and 59,809, one new public function, `hdr_to_srgb`, which nothing in the kernel calls. No signature changed.
