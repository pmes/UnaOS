# For the bench, from the file window (SR1835 on)

Read in the cloud container on the branch exec-rmbp-thumbmore, 2026-12-23. Nothing named here was changed.

1. **Two tables say who opens a file.** The host's is `usage_core::card::opener_of` (by the name's type: every picture Facet, every
   film and sound Stria, every text Tabula). The kernel's is what each program declares in its resources
   (unaos/res/<app>/app.res, read through type_registry_core's `BUILTIN`), an attribute a person can set over it, and
   video/quarry/openers.rs to run it. Where they differ:

   | type | the host's file window | the kernel's Quarry |
   |---|---|---|
   | image/heic, image/heif, image/avif, image/x-canon-cr2, image/x-nikon-nef | Facet | nobody declares it, though Facet's own core may decode it |
   | video/quicktime (.mov) | Stria | nobody declares it |
   | text/html | Tabula (it is a text) | Aether |
   | text/css, text/javascript, text/xml | Tabula | nobody declares it |
   | text/markdown, application/json | Tabula | the viewer that renders it, else the editor |
   | text/plain | Tabula | the editor where the person may write it, else the viewer |
   | a program | nobody | started |
   | a PDF | nobody | nobody |
   | a person's own choice for one file or one type | not asked | first |

   `BUILTIN` lives in a no_std core the host could link too. One table for both would be OPENER-ONE-TABLE; .html going to Aether is the
   first difference a person would notice.
2. **A bus lives in one process** (libs/bandy/src/synapse.rs, a tokio broadcast channel), so `matrix-view` on its own still finds
   nobody to open a file. Owed: MATRIX-BUS-PROCESSES, bandy's.
3. **Two faults of trash_core's index**, the record a volume without attributes keeps (FAT on UnaOS, every host volume now). Both were run
   against the core at ff004f896 with the in-memory volume of its own tests/core.rs (`Mem::new(false, false)`, home `/home/una`), and
   nothing was changed there. The host's file window goes round both; the kernel's `rm` and Quarry do not.
   - *A file named `.index`.* Input: `/home/una/.index` holding `a person's words`, no Trash yet; `trash(.., "/home/una/.index")`. It answers
     `Ok(".index")`, the file IS now the index, and the note is written into it: `a person's words/home/una/.index<TAB>.index<TAB>9`. `restore(".index")`
     answers `the original folder a person's words/home/una is gone`, and `empty` leaves `.index` with no bytes: the words are lost.
     Cure: `trash()` refuses a leaf equal to `INDEX` on the index store (usage_core's `trash::take` does it for the window).
   - *A line whose thing is gone.* Input: trash `/home/una/a.txt`; somebody removes `/home/una/.Trash/a.txt` by hand; trash `/home/una/new/a.txt`;
     `restore("a.txt")`. It answers `Ok("/home/una/a.txt")`: the new file is put where the OLD one was, for `restore()` takes the first line of a
     name. Cure: drop such lines before a new one is written (`matrix::bin`, `forget_what_is_gone`), or take the last line of a name.
4. **Two programs at one Trash** are kept apart by a lock only between windows of Matrix (`matrix::bin::turn`, a lock on the folder that holds the
   Trash). Anything else that writes `.Trash/.index` on a host would have to take it too.
5. **The kernel's Quarry has one journal for undo** (BP-storage-22, `live::undo`), with move, rename, copy and new folder in it. The file window's
   undo holds only what it sent to the Trash. When the UnaOS pane links `Window`, `Files::bin` there should go through that journal, or a
   person has two Ctrl+Z that know nothing of each other.
6. **SURFACE-LEAVE and WHEEL-NOTCH need two new messages in bandy, which only Peter grants.** Nothing of them is built. In full, as they would be
   appended at the very end of `enum SMessage` (libs/bandy/src/signals.rs):

   ```rust
   /// Face -> owner (SURFACE-LEAVE): how the person has Surface `url` now, whole, each time any of it changes and once when it begins
   /// to listen: whether it can be seen at all (its window is not minimised or on another desk), whether its window has the keyboard,
   /// and whether the pointer is over it. APPENDED so no earlier wire tag moves.
   SurfaceState { url: String, shown: bool, focused: bool, pointer: bool },
   /// Face -> owner (WHEEL-NOTCH): the `BrowserScroll` that follows came from a mouse's wheel, by this many notches; without one before
   /// it a scroll is in pixels. `surface` is the Surface's number (see `BrowserScroll`), omitted when 0. APPENDED likewise.
   SurfaceNotch { dx: f64, dy: f64, #[serde(default, skip_serializing_if = "no_surface")] surface: u32 },
   ```

   Beside them: `SurfaceNotch` in the two lists of `SMessage::surface()` and `surface_mut()`, two arms in `smessage_variant_name` and two new
   goldens in libs/bandy/tests/smessage_kats.rs. No existing variant, field or golden moves, and nothing that does not know them has to
   change, as far as was read and not yet compiled: the readers have a `_` arm, and aether-shell's coordinator passes on only what it lists.
   - What a person gets: the card goes when the pointer leaves the window, not ten seconds later; a hidden window stops looking at the disk (49 lstat
     and 0.21 ms every 2 s today); a touchpad's three pixels are no longer taken for a notch of a wheel.
   - The design is in design.md, passed by the seat for everything but the grant. Size: two files in bandy, gtk/image_view.rs and gtk/wire.rs, `fresh.rs`, face.rs.
7. **By size, a thing that was deleted stays drawn** and the view says "out of date; open it again" (frames/5-by-size.png). Counting anew at once would
   close what the person had gone into. Owed: MATRIX-TRASH-BYSIZE.
8. **HEIF peak brightness stated only in the coded picture** was not begun: it wants Chromium measured first. The rig is
   ../matrixgrid/stream-rig/stream.py.
9. **What a UnaOS face has to fill** is now one file that compiles without the standard library: unaos/libs/fs/usage_core/tests/una_face.rs.
   `Files::bin` is new and has a default (no Trash: Delete answers in words); so has `Text::ready`.
