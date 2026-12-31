# DEMUX-READ-SPANS-PLAYER (LEDGER SR1435-SR1438): the host Player reads a file through its source

MEASURE: PASS by the seat with conditions C1-C8. Built on the join 8dba0283b, which holds four lines: demuxspans,
striahostroads 8bcbefffd, striarender 7b208dd38 and striaexport fba3bd8f7. SR1434 (GNEISS-AUDIOTRACK-VECTORS) went
in first, as granted.

## ALIGN

- (a) **CODEX.** Stria is the A/V handler ("Playback with non-destructive A-B looping & bookmarking"), and Aether
  delegates A/V playback to it (docs/CODEX.md:22, :27, :41). This arc serves Stria's playback of a local file: the
  Player and the media bus Aether drives.
- (b) **BP-shape-2 / BP-handlers-4 / R104.**
  - The capability is reading media through a source the face supplies, never the file whole. It lives in the no_std
    cores both faces link: demux_core (`ReadAt`, `Demuxer::open_at`, `try_next_packet`; SR1422-SR1425) and audio_core
    (`io::Read`, `Decoder::seek_sample`; SR1426, MP3-FAST).
  - The lines this arc adds outside the cores are host-face only:
    - `stria::file_at` (`FileAt`, `Reader`, `read_exact`): the file-access platform arm.
    - `stria::media_open`: the host Player's door over that arm.
    - `media.rs` / `media_bus.rs`: the host Player and its bus.
    - `tools/play-check`: the host harness.
  - The ring-3 face's arm (user-stria's `PathAt` over `SYS_STAT` + `SYS_PATH_READ`, the opens and the refusal line) is
    the bench's, named in the arc's bench-note.md (wave36-seat/demuxspans/), not a port of this code: the cores carry
    the behaviour.
- (c) **Blueprint rows kept, checked against the diff.**
  - BP-handlers-6: the clause extended, with the honest limit in C6's words.
  - BP-handlers-4: no capability added to a face; `bare_seeks` stays FILEFACTS's one predicate, now asked by the Player
    too.
  - BP-shape-2: no core changed.
  - blueprint-check: 0 findings. oneface-check: 22 = baseline, 0 new.
- (d) **LAWS sections.** §3 (arcs, git, lanes), §4 (executors), §5 (gates and verification; R143 testing).

## Measured: what held a file before, and after (a 2-hour 8 Mb/s film: F = 7,206,329,933 B)

| site, before | what held it | peak |
|---|---|---|
| media_bus.rs `std::fs::read` | the whole file, until the move into the Player | F |
| media.rs `probe_audio_rate`: `Demuxer::open(bytes.to_vec())` | a second copy, while probing | 2F = 14.4 GB |
| media.rs `open_from`: `Demuxer::open(bytes.clone())` | Store::Mem, for the session | 2F during open, F steady |
| bare file: bus + probe + decoder copy + count copy + `AudioSrc::File { bytes }` + seek clone | up to three copies | 3F peak, 2F steady |

After (container costs measured in the arc's costs.md):
- A fragmented MP4 + mfra holds 313 KB of index. A progressive MP4 holds its table: 56 B a sample, about 29 MB for 2 h.
  A cue-less WebM holds its 30 MB table (DEMUX-MKV-NOCUES owed).
- One 32 KiB read-ahead per track while playing: 54 calls / 1.03 MB a second at 8 Mb/s.
- A bare file: the ByteStream window (at most 1 MiB) and the decoder.
- No copy of F anywhere, and one parse.
- Seek: a container seek is an index move plus the GOP's reads (fMP4 `load_at`: 3 calls / 34 KB). A bare file seeks
  through audio_core's exact seek (seek.md: a late WAV seek reads 65,536 B of 1.15 MB), instead of decoding, and
  reading, from sample 0.

## The rule

1. **One open, one parse.**
   - `Opened::from_source` / `from_bytes`. The bus and play-check ask `Opened::audio_rate` of the open the Player
     then plays.
   - A read fault at open is a named refusal, never "not media".
2. **A read fault stops by name; it never plays stale or mixed bytes.**
   - pump reads `try_next_packet`. A `Busy` is asked again next tick, with the cursor kept. A `Gone` gives
     `Tick::Stopped` and `Player::stopped()` = "demux: read failed: the file changed since it was opened (length a B,
     now b B)" or "... the file was rewritten since it was opened": the editor's own sentence.
   - Queued frames and unplayed samples are dropped, and the device is flushed and paused. Nothing new is presented;
     the frame on glass stays up (C2).
   - The bus fires one `MediaError`, then nothing for that url. A seek does not restart a stopped session.
   - The bare arm takes the fault's words from the Reader (`FaultSlot`), since audio_core's `Error::Io` has none.
3. **A rename keeps playing the opened inode.** A shrink, a growth or an in-place rewrite (mtime moved) stops.
   **The honest limit: a same-length rewrite inside one mtime tick is invisible.**
4. **The bare seek** goes through audio_core's exact seek where `nle::bare_seeks` holds and the point is exact, else
   from the top: exact either way (seek.md, the C4 table).
5. **The live MediaSource path** (media_source.rs journal tail, `Player::open_live`) is in memory by nature: out of
   scope, unchanged.

## FILEAT-GROW (C7): design only, owed; to be cut when LIVEGROW lands its host face

- `FileAt` keeps `len()` fixed at open and its "any change is Gone" rule; that is the default.
- A second, explicit mode, `file_at::open_growing(path)`, for a file still being written:
  - Inherent `grow(&self, new_len) -> Result<(), ReadFault>`. A smaller `new_len` is Gone ("the file shrank"); an
    equal one is a no-op; a larger one moves `len` (an atomic) and re-takes the head check.
  - Each read: an on-disk length below `len` is Gone. One at or above `len` is fine: an append past `len` stays
    invisible until `grow`.
  - The mtime check is dropped (appends move it). A rewrite from the start is caught by a 512 B head hash taken at
    open and at each grow.
- `grow` is NOT on the `ReadAt` trait: a reader core never grows its source.
- The torn-fragment rule composes: `len()` is the only visible end. A fragment (moof+mdat) or Cluster is indexed only
  when it lies wholly inside `len`; one crossing it is the torn tail, never indexed or presented. After `grow`, the
  owner asks the demuxer to extend from its last whole fragment (a `Demuxer::extend_at`, modelled on
  `open_partial_at`). `FileAt` never knows fragments, and the demuxer never sees bytes past `len`.

## Tests and go-reds (stria tests/spans_player.rs, 10)

- **SR1435** (path = bytes for MP4, Matroska, WAV; a shrink and an in-place rewrite stop with the sentence, nothing
  after, no blank, the ordinal kept, a seek no restart; a bare shrink stops through the Reader; Busy once resumes
  exactly; a rename keeps the opened file). Go-reds:
  - pump on `next_packet`: 3 red;
  - Busy as Gone: 1 red;
  - the Reader's words dropped: 1 red;
  - no Stopped guard: 3 red.
- **SR1436** (the bus: one MediaError by name, nothing after). Go-reds:
  - the bus on `std::fs::read`: red;
  - Stopped answered as MediaEnded: red.
- **SR1437** (per-format seek exact against the whole decode, the route stated; the late seek's reads bounded; path =
  bytes after a seek). Go-red: the route forced to the top, 2 red.

## Commits as built

| id | sha | what |
|---|---|---|
| SR1434 | 699446e8f | gneiss_pal vectors in the tree |
| SR1435 | 726cd81f2 | the Player on a source and the named stop |
| SR1436 | d7ba329a1 | the bus |
| SR1437 | 31085ef51 | the bare seek |
| SR1438 | this commit | play-check, blueprint, this record, the suites |

## Owed

- BARE-DOOR-READER (C5): the editor's bare door (FILEFACTS, nle.rs) still holds a bare file's bytes; it should read
  through `file_at::Reader`. nle.rs is in another executor's hands.
- FILEAT-GROW (C7): above.
- ORACLE-CHROMIUM-BUILD: v07.md.
- DEMUX-MKV-NOCUES, DEMUX-READ-TABLE: the arc's own, unchanged.
- A long Ogg's bisection cost: no long Ogg in the tree.
- Ogg Opus's seek route: no in-tree Ogg Opus.
- The ring-3 face's arm (user-stria): the bench's, bench-note.md.
- Struck (C4): the CBR-estimate line. MP3-FAST owns an untagged MP3's length.
