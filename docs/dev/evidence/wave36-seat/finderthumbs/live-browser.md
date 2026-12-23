# Which host face shows a person a list of files (FINDERTHUMBS SR1500, read at a2311d385 by what is compiled)

- **Linux GTK (lumen, una, aether-shell with `--features gtk`): none.** `libs/quartzite/src/spline.rs:105` returns an
  empty `gtk4::Box` ("GTK workspace is deprecated"); `libs/quartzite/src/platforms/gtk/mod.rs:349-352` comment out
  `spline`, `mega_bar`, `types`, `workspace`, so the Matrix list in `platforms/gtk/workspace/sidebar.rs:410-590` (the
  design's "host browser") and `reactor.rs` are in no binary. Re-enabling those four lines for one check gives 10
  errors before this arc (`spline::Event` drift in sidebar.rs:218, :291-294 and comms.rs:246, :386, :540-542), the
  same 10 with this arc's wiring and none in it (logs/sr1500-gtk-revive.txt). Owed QUARTZITE-GTK-WORKSPACE-REVIVE,
  then FINDERTHUMBS-GTK-WIRE (gtk-browser.patch applies whole at a2311d385, the SR1500 commit's parent; at
  1d2edb88e every file but its Cargo.lock hunk applies (`git apply --exclude=Cargo.lock`), and cargo writes the lock's line).
- **Linux Qt (lumen / aether-shell `--features qt`): live in the build, not compilable on this seat** (no Qt6:
  `pkg-config Qt6Core` not found). CORRECTED 2026-12-23 (SR1829): Qt 6.4.2 is installed here since 2026-12-17, and the
  face does not compile with it, 6 errors in quartzite's own code (../cardmore/for-bench.md): it is live nowhere. Rows: `libs/quartzite/src/platforms/qt/assets/qml/NexusPanel.qml:125-141` (a
  ListView over `MatrixModel`), the model `libs/quartzite/src/platforms/qt/vein_bridge.rs:441-460` (id, label, depth).
  A row delegate could take a picture through a QML image provider. Owed QUARTZITE-QT-BROWSER-THUMBS.
- **macOS (lumen, AppKit by `target_os`): live, macOS-only.** `libs/quartzite/src/platforms/macos/workspace/sidebar.rs:248`
  `outlineView:viewForTableColumn:item:` makes an `NSTableCellView` with an `NSTextField`; the cell's image view
  could take the row's picture. Not edited blind. Owed QUARTZITE-MAC-BROWSER-THUMBS.
- **Matrix's own window: none** (`handlers/matrix` has a `gtk` feature and no gtk code in `src/`). Since SR1829 it has one:
  `vessels/matrix-view`, on GTK and AppKit, over `matrix::face`.
- **UnaOS:** UNA.ELF's tree pane links matrix_core; linking `usage_core::browse` there is owed (no kernel line).
