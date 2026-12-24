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
3. **Two faults of trash_core's index**, the record a volume without attributes keeps (FAT on UnaOS, every host volume now). Not changed there;
   the host's face goes round both, the kernel's does not:
   - *A file named `.index`, moved to a Trash that has no index yet*, becomes the index: `trash()` (unaos/libs/fs/trash_core/src/lib.rs) looks only
     whether the name is taken. usage_core's `trash::take` refuses such a file; `rm .index` in Midden does not come that way.
   - *A line whose thing is gone stays.* When somebody clears `.Trash` by hand and later a thing of the same name goes there, `restore()` takes the
     FIRST line of that name and puts the new thing where the old one was. matrix::bin drops such lines before every Delete.
4. **Two programs at one Trash** are kept apart by a lock only between windows of Matrix (`matrix::bin::turn`, a lock on the folder that holds the
   Trash). Anything else that writes `.Trash/.index` on a host would have to take it too.
5. **The kernel's Quarry has one journal for undo** (BP-storage-22, `live::undo`), with move, rename, copy and new folder in it. The file window's
   undo holds only what it sent to the Trash. When the UnaOS pane links `Window`, `Files::bin` there should go through that journal, or a
   person has two Ctrl+Z that know nothing of each other.
