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
