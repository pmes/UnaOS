# sr1581-cure.patch and sr1582-cure.patch: DO NOT APPLY AS THEY STAND

The bench applied both to audio_core on exec-benchowed and had them reviewed independently (bench note of 2026-12-29, 12). Two faults:

- **B15, HIGH (sr1581-cure.patch, src/container.rs:334 and :339 after the patch).** The Vorbis cure sizes its silence from the file's own DiscardPadding with no bound. A two-packet WebM can ask for gigabytes and the program aborts; in a dev build the subtraction overflows and panics. Reached by playback and by sound-strip thumbnails.
- **B16 (sr1582-cure.patch).** A large stripped prefix is copied once per packet at open, so open can hang.

Both are cured on exec-benchowed (checked arithmetic, padding bounded by the packet's own sample count, the prefix copied once). The cures to use are the bench's commits there, not these files. The two test patches and the measurements (sr1581-1582-audio.txt) stand as the record of the faults they were written for.
