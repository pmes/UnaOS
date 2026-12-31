# DEMUX-READ-TABLE (LEDGER SR1476 / SR1477): a progressive MP4's sample table read where it lies

MEASURE: PASS by the seat (design passed before this executor; built from the previous executor's design and build plan,
with one deviation the seat ACCEPTED before it was built, and four conditions on it, below).

## ALIGN

- (a) **CODEX.** Stria is the A/V handler (docs/CODEX.md:22): playback and the editor. This arc serves both: the table
  every read of a progressive MP4 goes through.
- (b) **BP-shape-2 / BP-handlers-4 / R104.** The capability lives wholly in ONE no_std core, `unaos/libs/media/demux_core`
  (no dependencies). Its two callers are the host handler (handlers/stria, through gneiss_pal's `dsp::demux`) and the
  ring-3 ELF (unaos/crates/user-stria); the kernel links it too. No line lands outside the core: the faces already supply
  `ReadAt` (SR1423, SR1435). Opt-in (C2): no face changes in this arc; what each must change is callers.md
  (TABLE-CALLERS).
- (c) **Rows, checked against the diff.** BP-shape-2 kept (the core only). BP-shape-10 kept (no dependency). BP-handlers-4
  kept (no face copy). BP-handlers-6 kept and extended in place (one clause; the sheet stays at 119 lines): Stria reads
  through demux_core only, from the one parse (the same `parse_moov`) and one keyframe rule; the table's form changes
  behind an option.
- (d) **LAWS.** §3 (arcs, the blueprint front gate, ledger rows), §4 (an executor builds and proves its own fixture),
  §5 (verification by execution, a go-red for each claim, counts with their sha, no pipe scores), §8 R131 (measured
  first). R143 is not in this tree's RULINGS.md (it ends at R136); its terms are the brief's TESTING paragraph.

## The design as built

1. **TableAt per track** (src/table_at.rs): the `stts` runs, `stsc` runs and `stss` list as on disk, in the writer's own
   run type (`build::table::Runs<V>` = `Blocks<(u32, V), RUN_BLOCK>`: the writer pushes by `run()`, the reader pushes the
   file's entries and reads by `get()`); each keyframe's pts (found at open); checkpoints every 8192 samples (dts, the
   `stts` run, the chunk, its first sample); for `stsz` / `stz2` (or a constant size), `stco` / `co64`, `sdtp` and a
   `ctts` above 64 KiB only (file offset, count, width); entries read as 32 KiB pages through `ReadAt` with the try_
   forms, a small LRU per list per track (`OpenOptions::page_cache`, default 1, measured). `share()` shares through an
   `Arc`.
2. **The open reads the moov box by box** (`table_at::skeleton`): containers rebuilt, small boxes whole (mvhd, tkhd,
   mdhd, hdlr, stsd, elst, stts, stsc, stss, a small ctts, udta), the big lists' fixed fields only, each count checked
   against its box (SR1422); the same `parse_moov` reads the skeleton (`parse_trak` with no table), then the tables; the
   first and last chunk offset inside the file. One walk over the samples' times at open (memory, but a paged `ctts`
   streamed once: the named cost, 45 calls for the 2-hour film with B pictures): checkpoints, keyframe pts, min pts and
   max pts + duration (Track::duration_ns exact; sample_count = the stsz count), the iTunSMPB first pts.
3. **Seek**: the keyframe from memory (stss + its pts; without stss every sample is one, by bisection over pts), each
   track's position as the whole table's backward walk leaves it; then the first packet expands one sample: its chunk
   page, its size page(s), its payload (3 calls; 4 with a paged ctts).
4. **Lies** (SR1422's rules): counts not backed by their boxes refused; every count capped by `table_room` as the whole
   table; `stsc` first_chunk must increase; `stsc` + `stco` must describe the `stsz` count; checked times; at use a chunk
   or sample past the file is `Invalid(table_at::PAST)`, `index_trusted()` false, `table_refusal()` = (track, sample,
   offset). `Error` is matched exhaustively outside the crate (gneiss_pal image.rs, audio_core container.rs), so the
   offset is named by `table_refusal()`, not by a new variant.
5. **Decode order across tracks**: a k-way merge with `merge()`'s comparator (dts in ns, strict <, ties to the lower
   track) over each track's next sample. The comparator needs only dts, which is memory: the order is never materialised
   and only the picked sample is expanded.
6. **Fallible accessors** (SR1477): `try_track_samples`, `sample`, `count_before`, `keyframe_at_or_before`,
   `track_bytes` (read once, kept in an atomic), `try_samples_from`, `try_survey`; an index open is refused by name
   (`table_at::WINDOW`). demux_core's own readers answer wholly on a paged open: `survey` (through `try_survey`), `key`
   (`keyframe_ns` through `keyframe_at_or_before`; `duration_ns` from the Track), `colour` (`fill_colour`'s first sample
   through `sample` + `read_sample`), `facts` (Track fields; its Vec open is unchanged), duration and sample_count.

## Deviation (told to the seat before building; ACCEPTED)

The build plan's step 3 (time windows on the Lazy machinery) was not built. A window expansion reads every track's pages
at a seek (the 4-call seek cannot hold with two tracks), and `samples()` would hand out the window: a shorter slice that
looks complete (C1). Built instead: the lazy k-way merge above, and a `ctts` checkpoint every 1024 samples (an entry
index cannot come from the runs). The seat's conditions on it, as built:
1. each infallible accessor's doc says in its FIRST line that it is EMPTY on a paged open and names its twin (samples,
   track_samples, keyframe_before, samples_from, first_sample);
2. one test (`the_accessors_that_answer_empty_on_a_paged_open_are_a_closed_set`) asserts each empty with `paged()` true,
   and reads the sources so a new accessor cannot join unnoticed;
3. callers.md lists per outside caller the twin to move to, and when TABLE-CALLERS may flip the default;
4. demux_core's own readers never use the infallible ones on a paged open (6. above).

## Not built here (owed)

- TABLE-CALLERS: the outside callers move to the twins (callers.md), then the default may flip.
- TABLE-FIRST-PTS: a `first_pts(i)` twin from the held min pts (the callers' "min pts over track_samples"; today
  `try_survey` answers it but reads a paged ctts whole).
- A long table with variable durations holds its `stts` as on disk (8 B an entry): the held bound is for the common
  shape (constant frame rate).
