# The Qt face of quartzite: its state at f9a9fec16 (measured for the bench)

**Bench note.** Linux has no file-browser sidebar that builds in either face today. GTK's is dead by comment:
`libs/quartzite/src/platforms/gtk/mod.rs:349-352` comment out the workspace module, and `spline.rs:105` returns an empty
Box. Qt's is eleven compile errors and one event-model decision from compiling. The Mac's
(`platforms/macos/workspace/sidebar.rs`) is the only live file browser. Nothing in this directory is landed code;
`qtrevive-wip.diff` holds the six fixes, unapplied.

## How it was measured

- Seat: Ubuntu 24.04 (noble). Qt 6.4.2 from the distribution's apt mirror: `qt6-base-dev qt6-base-dev-tools
  qt6-declarative-dev qt6-declarative-dev-tools qt6-qpa-plugins qml6-module-qtquick qml6-module-qtquick-controls
  qml6-module-qtquick-layouts qml6-module-qtquick-templates qml6-module-qtquick-window` (a builder needs these;
  qmake6 and qmllint land in `/usr/lib/qt6/bin`).
- Check: `QMAKE=/usr/lib/qt6/bin/qmake6 cargo check -p lumen --features qt`. cxx-qt-build 0.9.1 and the cxx-qt crates
  build against Qt 6.4.2; quartzite then fails.
- `qmllint libs/quartzite/src/platforms/qt/assets/qml/NexusPanel.qml` exits 255: it cannot resolve
  `import com.unaos.lumen 1.0` or `MatrixModel`, which come from the cxx-qt build that does not link. No offscreen load
  was possible (no binary).

## The eleven errors

First layer (name resolution; rustc stops here at the tip):

| # | file:line | what it is | the smallest right fix (in qtrevive-wip.diff) |
|---|---|---|---|
| 1 | `libs/quartzite/src/platforms/qt/window.rs:21` | `crate::NativeWindow` unresolved | see 1-3 below |
| 2 | `libs/quartzite/src/spline.rs:9` | `crate::NativeWindow` unresolved | same |
| 3 | `libs/quartzite/src/lib.rs:142` | `NativeWindow` not in scope | same |
| 4 | `libs/quartzite/src/platforms/qt/window.rs:22` | `use gneiss_pal::Event`: gneiss_pal has no `Event` | `use crate::Event` (quartzite's `spline::Event` re-export, `lib.rs:34`; rustc's own suggestion) |
| 5 | `libs/quartzite/src/platforms/qt/vein_bridge.rs:22` | same | same |
| 6 | `libs/quartzite/src/platforms/qt/vein_bridge.rs:529` | `HistoryItem` has no `sender` (it has `origin`, `display_name`, `content`, `timestamp`, `is_chat`) | `display_name.unwrap_or("Unknown")`: what the GTK face (`platforms/gtk/workspace/reactor.rs:89`) and the macOS face (`platforms/macos/workspace/chat_manager.rs:339`) show; Vein's vault fills it with the sender (`handlers/vein/src/vault.rs:343`); `origin` is an enum of who, not a name |

Errors 1-3 have one cause, and it is a real defect whoever revives the face must know. The Qt `NativeWindow` IS defined
(`lib.rs:78-81`, beside the other platforms'), but `lib.rs:76` is a dangling `#[cfg(all(target_os = "linux", feature =
"gtk"))]`: an attribute line with no item, before the `// --- Linux (*nix) / Qt ---` comment. It attaches to the next
item, so the Qt definition needs gtk AND qt. The fix deletes that one line; GTK-only builds are unchanged. Its twin is
`lib.rs:53`, a dangling `#[cfg(target_os = "macos")]` before the Windows block that attaches to the Windows
`NativeWindow`. It is harmless on Linux and was left untouched (macOS/Windows side).

Second layer (type checking, reached once 1-6 are fixed):

| # | file:line | what it is |
|---|---|---|
| 7-10 | `libs/quartzite/src/platforms/qt/vein_bridge.rs:265`, `:313`, `:325`, `:335` | `Event::Input { target, text }`; the variant is now `{ target, content, origin }` (`spline.rs`): a rename plus an `origin` to choose |
| 11 | `libs/quartzite/src/spline.rs:113` | `GLOBAL_TX.set(_tx_event)`: lumen hands the bootstrap a `Sender<bandy::SMessage>`, the Qt bridge's `GLOBAL_TX` (`platforms/qt/window.rs:35`) is a `Sender<spline::Event>` |

## The one decision they need

Error 11 is the event model, not drift. The bridge builds the UI-local `spline::Event` in nine sends
(`vein_bridge.rs:257-482`) and puts them on a channel that now carries `bandy::SMessage`:

- **Have SMessage twins lumen handles:** `UiReady` (vein_bridge.rs:257; lumen `vessels/lumen/src/main.rs:158`) and
  `ToggleMatrixNode` (vein_bridge.rs:482; lumen main.rs:167).
- **Have none 1:1:** the five chat `Input` sends (vein_bridge.rs:263, :311, :321, :323, :333, two of them
  `::CANCEL::`), `LoadHistory` (:274) and `DispatchPayload` (:304). `SMessage::UserPrompt(String)` is the nearest for a
  chat line; nothing names history paging, a dispatch payload or a cancel.
- **The old path:** the GTK face translated `Event` to `SMessage` in `platforms/gtk/workspace/translator.rs`, which is
  in the dead GTK workspace (above).

What each chat send becomes (or whether the bridge moves to SMessage at all) decides how the Qt face behaves. That is
the bench's and Peter's to rule, not a patch's: a chat that silently does nothing is worse than one that does not
build.

**What the Matrix pane alone would need:** errors 1-6, then `GLOBAL_TX` carrying what lumen reads, with `UiReady` and
`ToggleMatrixNode` mapped to their SMessage twins. The pane's rows come from `MatrixModel` (`vein_bridge.rs:441-460`,
roles `matrixLabel` and `idRole` at :517) and NexusPanel.qml:125-160 draws them; the chat sends would still need the
ruling above before the crate compiles.
