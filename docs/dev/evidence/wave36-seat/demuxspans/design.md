# DEMUX-READ-SPANS — design (executor demuxspans, cut 33fc0ac51, ledger SR1422-SR1427)

## ALIGN
- (a) **Handler:** Stria (CODEX §2 A/V, "Premiere, VLC": playback and the editor). **Seam:** shared-core. demux_core's
  CHARTER (`unaos/libs/media/demux_core/src/lib.rs:6-10`) says it "does no I/O: the caller hands it the file's bytes".
  This arc keeps "no I/O" and changes "the bytes" to "a source the caller hands it". The face supplies `len()` and
  `read_at()`. The core decides what to read and when.
- (b) **ONE core (BP-shape-2, BP-handlers-4, R104):** `unaos/libs/media/demux_core`, `#![no_std]` + alloc, no
  dependencies. The `ReadAt` contract, the bounded read-ahead and every parse over it live there. Its two callers:
  - the **host handler**: `handlers/stria` `Sources` / `Media` (`nle.rs:152-185`, through gneiss_pal's
    `dsp::demux` re-export);
  - the **ring-3 ELF**: `unaos/crates/user-stria` (`main.rs:315` opens; audio through
    `audio_core::container::open_demuxed`, `main.rs:343`).

  The kernel also links the core (vplay / player at a764e87ca). It keeps its `Vec` opens, unchanged, and no kernel line
  moves.

  Lines outside the core, each face-only:
  - host `handlers/stria/src/file_at.rs` (new): a `std::fs::File` pread, the file-access arm, and the `Sources` and
    face lines that hand it a path instead of bytes;
  - ring 3 (the bench's): `PathAt` over `SYS_STAT` + `SYS_PATH_READ` (user-stria `sys.rs:73-97` already wraps both),
    in a one-page note.

  audio_core's container door (`container.rs`, plus the unit access of `AacSource`, `aac/mod.rs:332-381`) is the same
  core family (BP-handlers-4: `demux/.../audio_core`). It moves onto the spans read in this arc (commit 5), because ring
  3 cannot drop the whole file while its sound still needs `Demuxer::bytes()`. If the seat strikes commit 5, it becomes
  owed DEMUX-READ-SPANS-AUDIO.
- (c) **Rows, checked against the diff:**
  - **BP-shape-2:** kept. The contract is in the core and the faces only implement it.
  - **BP-shape-10:** kept. demux_core's `[dependencies]` stays empty, and the host `FileAt` is std only.
  - **BP-handlers-4:** kept. demux_core and audio_core remain the shared cores, with no face copy of a parser.
  - **BP-handlers-6:** kept. Stria reads through demux_core only, from the one parse and sample table: same fns
    (`key_at_or_before`, `keyframe_before`, `samples_from`, `derive_dts`, `open_indexed`, `load_at`, `leading_skip`,
    `fill_colour`). One clause is added in place in commit 6, naming `ReadAt` / `open_*_at` with the anchor `src/at.rs`;
    handlers.md stays at 119 lines.
  - **BP-handlers-14:** kept. `Sources` opens a reel by `open_indexed` + `derive_dts`, now `open_indexed_at`.
  - **BP-shape-4:** kept. The names are subsystem names (`ReadAt`, `Fetch`, `FileAt`).
  - **BP-ring3-1:** kept. No ABI number or layout changes; ring 3 uses `SYS_PATH_READ` as it is.
- (d) **LAWS:** §3 (the blueprint is the front gate, ledger rows, no adjacent improvements), §4 (an executor builds and
  proves its own fixture; no battery), §5 (verification by execution, go-red each, counts carry their sha, a pipe never
  scores), §8 R131 (measured first). R104 applies, and R143 as the brief quotes it: R143 is not in this cut's
  RULINGS.md (NOTFOUND at 33fc0ac51).

## 0. Measured at 33fc0ac51 (scratch probes `probe/src/main.rs`, `probe/src/bin/layout.rs`; logs in `logs/`)
1. **Containers demux_core opens, and their callers.** MP4 progressive and fragmented (`mp4.rs`), Matroska / WebM
   (`mkv.rs`), and WAV (`wav.rs`, only through `open_wav*`).
   - Ogg, ADTS, raw MP3 and FLAC are audio_core's own readers (`ogg.rs:198`, `opus/mod.rs:72`, `vorbis/mod.rs:950`),
     not demux_core's: out.
   - HEIF (`heif.rs`, Facet's image items) and WebVTT are not playback: out.
   - The MSE path (`fragment.rs:235,256,321,364`) opens in-memory segments of one append: it stays on the slice.
2. **Every place the reader slices the file.**
   - lib.rs: `probe` :293, `open_with` :318-350, `sample_data` :383, `packet_at` :418-425, `read_span` :824-844,
     `hevc_nal_type` :876-879, `first_sample` :889-896.
   - mp4.rs:
     - the top walk: `boxes` :40, `box_at` :56, `boxes_partial` :117, `top_whole` :146 (which scans the tail for zeros
       at :149-150);
     - `parse` :188;
     - `parse_moov` / `parse_trak` / `parse_stsd` / `build_table` / `colour_boxes` / `btrt_box` / `itunsmpb` /
       `parse_esds` :232-827, all inside the moov;
     - `parse_moof` :829-913;
     - `parse_index` :946-1065 (sidx, then mfro at len-16, then the mfra, then a `box_at` at EVERY index position
       :1034-1039, then the first moof's tfdt);
     - `load_span` :1069;
     - `chpl_chapters` / `qt_chapters` :1152-1210 (these read the chapter samples' bytes).
   - mkv.rs: `read_el` :130, `kids` :145, `uint` / `float` / `string` :156-177, `segment` :192, `parse` :244,
     `parse_track` :290, `parse_cluster` :408, `block` :477, `parse_index` :658 (Cues, plus one `read_id` at EVERY
     CueClusterPosition :740), `load_span` :780, `chapters` :869.
   - wav.rs: `is_wav` :22, `parse` :83-152 (a chunk walk), `rf64_*` :160-193.
   - facts.rs `facts_of` / `chapters_of` :41,59 and survey.rs `survey_of` :70 take a slice and open it whole.
3. **Read pattern, 2-hour shape** (180,000 avc1 frames at 25 fps, an IDR every 25, and 337,500 AAC units, as
   reader.md; `logs/layout-2h.txt`):
   - **Progressive** (co64): ftyp 32 B, then moov 6,239,821 B, then mdat. An open reads the three top headers and the
     whole moov.
   - **Fragmented, 1 s fragments** (the writer's per-track fragments): 13,500 moofs, the biggest 952 B.
     - With a sidx: 162,040 B of sidx, read first.
     - With an mfra: mfro (the last 16 B), then mfra 393,372 B.
     - Either way the index check reads one header at every distinct index position.
   - **WebM, ~1 s Clusters:** 7,188 Clusters and 524,688 blocks.
     - With Cues: 122,226 B of Cues, reached through the SeekHead, then one id read at each CueClusterPosition.
     - Without Cues: a full open walks every block header.
4. **What a sample hands the caller today.**
   - `sample_data` returns a borrow of the file (`lib.rs:383`).
   - `packet_at` / `next_packet` return an owned copy (`Packet.data`).
   - `first_sample` returns a borrow, and `bytes()` / `into_data()` return the whole file.
   - The callers:
     - host Stria:
       - `next_packet` at `nle.rs:343,407,2729`;
       - in decode_swap, the `sample_data` / `packet_at` parameter-set walk (`decode_swap.rs:286`) and
         `Arc::as_ptr(&demux.bytes())` as an identity key (`:249`);
       - `nle.rs:160-162`, which reopens whole from `bytes()`;
       - `nle.rs:712` and `:1204`, which use `bytes().len()` as the file length;
     - audio_core: `bytes()` (`container.rs:83`), `sample_data` (`:180,:193`) and `packet_at` (`:405`);
     - kernel and user-stria: `next_packet`, `packet_at`, `sample_data` and `samples_from` on `Vec` opens.
5. **Callers of the table API** (`samples()` / `track_samples()` / `samples_from()`, outside demux_core):
   - stria src 15, stria tests 25, gneiss_pal 2, audio_core 6, export_core tests 2, h264enc_core tests 1,
     user-stria 1, and the kernel at a764e87ca 11 (`vplay.rs` / `player.rs`);
   - lists in `logs/table-readers-*.txt`.
   - None of these must change: the table API is the same over both stores.
   - Correction to reader.md's "61 in 7 crates": its sbc_core, audio_core mp3, kernel `bt/avdtp.rs:813` and aether
     devtools hits are same-named methods on other types (sbc `Config::samples`, the mp3 header, the devtools
     timeline), not demux_core.
6. **The memory today** (reader.md): the whole file plus the table (7.2 GB plus 29.0 MB at 2 h, 8 Mb/s). An indexed
   open adds 0.3-1.0 MB of index plus about 2.8 KB per loaded window.
7. **Lying files against today's reader** (`logs/lying-today.txt`; each case run through open / open_partial /
   open_indexed in its own child; the allocator refuses above 1 GiB). These are the findings:

   | case | today |
   |---|---|
   | stsz sample_size 1, count u32::MAX | ABORT: allocation of 17,179,869,180 B (`mp4.rs:629` `vec![fixed; n]`) |
   | co64 chunk offset u64::MAX-4 | PANIC add overflow `mp4.rs:739` |
   | ctts every count u32::MAX | HANG > 20 s (`mp4.rs:787` loop, no bound) |
   | elst v1 two empty edits of i64::MAX | PANIC add overflow `mp4.rs:368` |
   | elst media_time i64::MIN | PANIC sub overflow `mp4.rs:796` |
   | tfdt v1 = i64::MAX-4 | PANIC add overflow `mp4.rs:906` |
   | Cluster Timestamp i64::MAX, rel +1 | PANIC add overflow `mkv.rs:495` |
   | EBML lacing, 256 sizes near 2^56 | PANIC add overflow (`mkv.rs:549`, `sizes.iter().sum()`) |
   | DefaultDuration 2^62, laced | PANIC mul overflow `mkv.rs:566` |
   | pts i64::MIN and i64::MAX, no durations | PANIC sub overflow `mkv.rs:602` (`fill_durations`) |

   Refused by name today, kept: a top largesize of 2^63, a trun count of u32::MAX, and a Segment size past the end.
   tfhd base_data_offset u64::MAX-4 opens; its samples are in bounds, because the data offset wraps through `as i64`.
   Release builds wrap where debug panics. The ABORT happens in every profile.

## 1. The contract (new `unaos/libs/media/demux_core/src/at.rs`, CHARTER line: Stria shared-core)
```rust
pub trait ReadAt: Send + Sync {
    /// The source's length in bytes, fixed for the life of an open (a growing file is read to its length at open).
    fn len(&self) -> u64;
    /// Read up to buf.len() bytes at `offset`. Ok(n): 1 <= n <= buf.len() (a short read is allowed); Ok(0) only when
    /// offset >= len() or buf is empty. Err: the face's fault, its words kept.
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault>;
    /// The whole source as one slice when it already is one (a memory open): the reader borrows instead of copying.
    fn as_slice(&self) -> Option<&[u8]> { None }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadFault { Busy(String), Gone(String) }   // Busy: try again (EAGAIN / EBUSY / WouldBlock). Gone: will not read.
```
- **`&self`, not `&mut self`.**
  - `Demuxer::share()` needs two cursors (picture and sound, on two threads on the host) over one source, with no lock
    in a no_std core.
  - A positional read is stateless on every face: pread, `SYS_PATH_READ` with its offset, and a slice.
  - `Send + Sync` keeps `Demuxer` Send + Sync, which the host's `Arc<Sources>` across render threads needs.
- **The ONE loop** over the contract, `read_exact(src, off, buf)`:
  - the range is checked against `len()` with checked arithmetic before the call (Truncated);
  - short reads are looped;
  - `Ok(0)` inside the length is `Error::Read(Gone("the source returned no bytes inside its length"))`;
  - `Ok(n > buf.len())` is `Gone("the source claimed more bytes than asked")`;
  - a fault passes up with its words.
- **`Error` gains `Read(ReadFault)`.** Its Display is `read busy (try again): <words>` or `read failed: <words>`. That
  breaks two exhaustive matches, which gain one arm each: `libs/gneiss_pal/src/dsp/image.rs:221-224` and
  `audio_core/src/container.rs:35-40`. The kernel has none (git grep at a764e87ca).
- **A fault refuses the WHOLE operation.**
  - An open returns `Err`, never a partial table.
  - `load_at` leaves the window it had.
  - `try_next_packet` returns `Err` and does not move the cursor, so a Busy is retried by calling again.
  - A Read fault never marks an indexed span as ended. Only a structural refusal does, as today (`lib.rs:805-808`).
- **The memory store.** `impl ReadAt` for a `Mem(Vec<u8>)` gives `as_slice() = Some`. `Demuxer`'s
  `data: Arc<Vec<u8>>` becomes `store: Store { Mem(Arc<Vec<u8>>), At(Arc<dyn ReadAt>) }`. On a `Mem` store
  `bytes()`, `into_data()`, `sample_data()` and `first_sample()` stay zero-copy and byte-identical. On an `At` store
  they answer empty, as documented. Every `At` caller in this arc uses the fallible forms below, held by a test that
  greps them.

## 2. The mechanism: ONE parse over a bounded window (`Fetch`, crate-private, at.rs)
- **The window and its reads.** `Fetch { src, len, mem: Option<&[u8]>, win_at, win: Vec<u8> }`.
  - `get(off, n)`, with n <= READ_AHEAD, returns `&[u8]`, served from the window when it covers the range.
  - Otherwise the window is refilled at `off`:
    - READ_AHEAD = 32 KiB (= `PATH_IO_MAX`, one ring-3 call) when the request is within READ_AHEAD of the window's end
      (a sequential walk);
    - PEEK = 512 B when it jumps farther (past a payload, or to an index position).
  - On a `Mem` store `get` borrows the slice: no window, no copy, no allocation.
  - `region(off, n)` returns `Cow<[u8]>`. It is a whole box or element (moov, a moof, sidx, mfra, EBML header, Info,
    Tracks, SeekHead, Cues, Chapters, the WAV `fmt ` / `ds64`) read into one Vec in READ_AHEAD calls. It is refused as
    `Unsupported("a header element larger than 64 MiB")` above HEAD_MAX = 64 MiB; the 2 h moov is 6.2 MB. On `Mem`
    it is borrowed.
  - The window and regions belong to the parse call and are dropped with it.
- **No second parser.** The region parsers are TODAY's fns over a slice, unchanged in body:
  `parse_moov` / `parse_trak` / `parse_stsd` / `build_table` / `colour_boxes` / `btrt_box` / `itunsmpb` /
  `parse_esds`, `parse_moof`, the sidx / tfra loops, `info` / `track_entries` / `parse_track` / `colour_master`, the
  Cues loop, `fmt_of`, `rf64_*`, and `read.rs`'s `Reader`.
  - Their `BoxHeader` / `El` positions become region-relative.
  - The only fn that needs the absolute position is `parse_moof`: a new `at: u64` parameter (the moof's file offset)
    replaces `moof.start` (`mp4.rs:851-852`).
  - Sample offsets from stco / co64 / trun / tfhd are already absolute.
- **File walks use the same header decoder as the region walks.**
  - MP4: `box_at`'s header parse becomes `box_head(prefix, p, to)`. `boxes` (in a region) and the top walk (over
    `Fetch`, a 32 B prefix) both call it.
  - Matroska: `read_el` becomes `el_head(prefix, p, limit)`, called by `kids` (in a region) and by the Segment, Cluster
    and BlockGroup walks (over `Fetch`, a 12 B prefix).
- **The top-level walks over `Fetch`:** `top_whole`, `boxes_partial`, `parse_index`'s walk to the first moof,
  `load_span` (MP4); `segment`, `parse`, `parse_cluster`, `parse_index`'s walk to the first Cluster, `load_span`,
  `chapters` (Matroska); the WAV chunk walk.
  - **`block()`** takes the block's head bytes and its true length. Frame sizes come from `total - pos`, never from
    the head's length. The head is read as min(len, 256 B) first. On `Truncated` with more block left, it is re-read as
    min(len, LACE_MAX = 256 KiB). A lace table longer than that is `Unsupported("Matroska lace table longer than
    256 KiB")`.
  - **The torn-fragment rule (SR1405) is kept exactly.** `top_whole` is the same walk; its "zeros to the end" scan
    reads the tail in READ_AHEAD chunks, and only on a file whose box header is all zero. `parse_index` keeps "cut
    short: open whole", and `parse`'s last-fragment drop is unchanged. torn_moof.rs's fixtures join the equivalence
    proof.
- **Opens (additive; the `Vec` opens become adapters `open(v) = open_at(Mem(v))` through the same code):**
  - `Demuxer::open_at` / `open_partial_at` / `open_indexed_at` / `open_wav_at` / `open_wav_partial_at`, each taking
    `Arc<dyn ReadAt>`;
  - `wav::is_wav_at(&dyn ReadAt)`;
  - `probe` is called on the source's first 8 bytes (one `probe`);
  - `facts_of`, `chapters_of` and `survey_of` keep their slice signatures (over `Mem`).
- **Hostile input: every offset and length from the file is checked with checked arithmetic BEFORE any read or
  allocation.** In commit 1 on the slice path, then carried:
  - a box or element extent against its parent and `len()`;
  - a region against HEAD_MAX;
  - stsz fixed-size `n * size <= len` before `vec!`, and `with_capacity` only after a count is backed by bytes;
  - the ctts inner loop stops at n;
  - elst sums, `media_time - shift`, `dts + c - shift`, tfdt and trun accumulation, the co64 chunk cursor,
    `cluster_ts + rel`, `pts + k*dd`, and lace sizes and their sum each become `checked_*`, refused by name
    (`Invalid("... overflows")`);
  - `fill_durations`' gap is a `checked_sub`, which a contradiction refuses.
- **What I will NOT duplicate:**
  - no second parser, header decoder, table or keyframe search;
  - `key::keyframe_ns` (`key.rs:21`) is unchanged: it shares, `load_at`s and answers, and its share carries the same
    `Arc` source;
  - `survey`, `facts` and `merge` are unchanged;
  - fragment.rs stays on `Mem`;
  - `moof_has_tfdt` (`fragment.rs:425`) runs on the moof region as today.

## 3. A sample's bytes, without the whole file
- `Demuxer::read_sample(&self, s, out: &mut Vec<u8>) -> Result<(), Error>`. `out` is cleared and filled with the
  payload (no frame_prefix, as `sample_data`). It allocates at most `s.size`, already checked against `len()` at open
  (`lib.rs:343-347`), so the allocation is bounded by the largest sample. `out` is reused across calls.
- `Demuxer::read_range(&self, off, buf)` serves audio_core's MP3 unit stream.
- `try_packet_at(&self, s) -> Result<Packet, Error>`.
- `try_next_packet(&mut self) -> Result<Option<Packet>, Error>` keeps a **cursor window** (`Demuxer` field, READ_AHEAD,
  empty until the first `At` read; `share()` starts empty).
  - A sample inside it is copied out.
  - A sample of <= 32 KiB outside it refills it at the sample's offset.
  - A sample larger than 32 KiB is read straight into the packet.
- `next_packet` / `packet_at` stay, unchanged on `Mem`. On `At` a fault gives `None` without advancing, or an empty
  payload; the host's three `next_packet` loops move to `try_next_packet`.
- `file_len()` and `source_key()` (the store's `Arc` pointer: decode_swap's identity).
- Internal readers through reads:
  - `fill_colour` reads the first video sample into an owned Vec, on both stores;
  - `hevc_nal_type` reads 6 B. On a fault it answers `None`, so LEADSKIP falls to rule 3 (skip): stated, and the decode
    that follows faults by name.
- **Indexed opens over spans:**
  - `open_indexed_at` holds the index;
  - `load_at` / `load_next` run `read_span` through a `Fetch` over the same `Arc` source;
  - `seek_track` → `load_at`, `samples_from` and `keyframe_before` work on the loaded window exactly as today.

## 4. Memory and cost (calls of <= 32 KiB; 2-hour shape; measured by the counting source in commit 4)
| operation | reads issued | bytes read | reader holds |
|---|---|---|---|
| progressive open | ~193 (moov 6,239,821 / 32 KiB + 2 header windows) | ~6.3 MB | table 29.0 MB (DEMUX-READ-TABLE) + transient moov 6.2 MB |
| fMP4 + sidx `open_indexed_at` | 1 + 5 (sidx) + 1 PEEK per distinct moof (7,200 at 1 s, both tracks; 13,500 in the writer's per-track layout) + 1 | ~0.16 MB + 512 B x positions | index 313,228 B |
| fMP4 + mfra | 1 + 1 (mfro) + 12 (mfra) + PEEKs + 1 | ~0.4 MB + PEEKs | index 1,003,852 B |
| WebM + Cues | 1 + 4 (Cues) + 7,188 PEEKs | ~0.12 MB + PEEKs | index |
| WebM, no Cues (full open fallback) | about one PEEK per block header past a payload (~180k at 8 Mb/s) + sequential refills | headers + PEEKs | table |
| seek, progressive | 0 | 0 | — |
| `load_at`, fMP4 | 1 (moof <= 952 B) | <= 32 KiB | + one span (~2.8 KB) |
| `load_at`, WebM | one Cluster walk (~72 blocks: 25-75) | — | + one span |
| playback, 8 Mb/s | ~31 window refills/s + one direct read per sample > 32 KiB | ~1 MB/s | + 32 KiB cursor window |
- **The index check stays as today:** every distinct index position must begin a moof or a Cluster, else the whole
  open. That is one PEEK each, 7,200 calls at 2 h. This keeps `open_indexed`'s fallback semantics byte-identical; the
  cost is stated, not hidden.
- **Target, held:**
  - an indexed open holds the index plus one span plus 32 KiB per cursor, independent of the file's length;
  - a progressive open holds the table only, plus the transient moov;
  - the `Mem` path allocates nothing new.

## 5. Files and the shape of each change
- `demux_core/src/at.rs` (new, under 600 lines): `ReadAt`, `ReadFault`, `Mem`, `read_exact`, `Fetch`, the payload API
  (`read_sample`, `read_range`, `try_packet_at`, `try_next_packet`, `file_len`, `source_key`), and the `_at` opens'
  shared door.
- `lib.rs`: the `Store`, `Error::Read`, `open_with` over a source, the `Mem` adapters, `read_span` / `load_next` /
  `first_sample` / `hevc_nal_type` through reads, `fill_colour` (colour.rs) through an owned read.
- `mp4.rs`: `box_head`, the top walks over `Fetch`, regions, `parse_moof(.., at)`, chapters over `Fetch`, and the
  checked arithmetic.
- `mkv.rs`: `el_head`, the walks over `Fetch`, `block(head, total, ..)`, and the checked arithmetic.
- `wav.rs`: the chunk walk over `Fetch`, `is_wav_at`, `open_wav_at` / `open_wav_partial_at`.
- `libs/gneiss_pal/src/dsp/image.rs:224`: plus one arm. `audio_core/src/container.rs:39`: plus one arm, in commit 2.
- audio_core (commit 5):
  - `container.rs`: `UnitReader` over `Demuxer::read_range`; `MkvTrack` keeps an owned packet buffer, and its `new`
    sizing walk reads each packet once; `PcmSource` uses `try_packet_at`;
  - `aac/mod.rs` `AacSource`: its `data: Arc<Vec<u8>>` becomes the `Demuxer` with its `Sample` units, read by
    `read_sample`. The AAC decode is untouched.
- stria (commit 6):
  - `src/file_at.rs` (new, ~80 lines): `FileAt { file, len }`. Unix `FileExt::read_at`, Windows `seek_read`.
    `WouldBlock` / `Interrupted` map to Busy, anything else to Gone with the io error's words.
  - `nle.rs`: `Media::open_at(src)`, with `Media::open(bytes)` its `Mem` adapter; `:160-162` reopens over the same
    source; `:712` and `:1204` use `file_len()`; `:343,:407,:2729` use `try_next_packet`, mapping a fault to
    `RenderError::Demux`; `Sources::add_file`, `set_proxy_file` and `relink_check_file` sit beside the bytes forms,
    which stay for tests and synth.
  - `decode_swap.rs`: `:249` uses `source_key()`, and `:286` uses `read_sample` / `try_packet_at` into one reused Vec.
  - `nle_face.rs`: `:5091`, `:5940` (proxies), `:8422` (watch reload; `n` = `file_len`), `:13249` (relink) and `:18646`
    (document load) pass the path. The face then never reads a reel whole.
- Docs: `docs/dev/blueprint/handlers.md` (BP-handlers-6 clause, in place), the `docs/dev/LEDGER.md` rows, and the
  evidence under `docs/dev/evidence/wave36-seat/demuxspans/`: this design, logs, the probes, and `bench-note.md`, the
  one page of what ring 3 supplies (`PathAt`: `SYS_STAT` size, `SYS_PATH_READ` at an offset, -EAGAIN / -EBUSY → Busy,
  else Gone; then `open_at` / `try_next_packet` / audio_core's door unchanged).

## 6. Tests (new files, each under 1,500 lines; written first, red on today's reader or on the mutation named)
- **`tests/spans_lying.rs`:** the 10 failing cases above plus the 5 kept ones, through every open kind, on the slice
  AND on a counting source. Each case must give a named refusal, under 2 s, and no single allocation above
  max(file length, HEAD_MAX); a capped allocator makes over-allocation an abort. Red on today (it aborts or panics).
- **`tests/spans.rs`, the equivalence proof.** Fixtures:
  - every writer fixture in the tree: progressive stco / co64 / edits / sdtp / colour / btrt / chpl / QuickTime
    chapter track; fragmented with sidx / mfra / torn (torn_moof.rs's builders); mkv Xiph / Fixed / EBML lacing, block
    groups, unknown-size Segment and Cluster, Cues, Colour, DiscardPadding, chapters; WAV PCM / float / EXTENSIBLE /
    RF64 / partial;
  - the 4 committed `audio_core/tests/data/aac/m*.m4a`.

  For each, slice versus counting source (`as_slice` None), compare: format, tracks (`Track: Eq`: config, colour, edit,
  smpb, btrt), `samples()`, the declared duration, `index()`, `edit_list`, `survey()`, `keyframe_before` /
  `samples_from` at 5 times, `derive_dts` + `fill_colour` results, the `load_at` windows, every sample's bytes
  (`read_sample` == `sample_data`), and the whole `try_next_packet` sequence == `next_packet`.
  - Short-read sources of 1 B and of 32 KiB per call give the same answers.
  - The fault sweep: a source that fails (Gone) at call k, for every k below the run's call count, gives no panic, an
    `Err(Read(Gone))`, and never an `Ok` with fewer samples. Busy at k, then retried, gives identical results.
  - A test greps stria src for `sample_data(` / `.bytes()` / `next_packet()` on `At` reels: zero.
  - **Go-red:** mutate `Fetch`'s refill offset by one; mutate `read_exact` to accept `Ok(0)`.
- **`tests/spans_heap.rs`, a counting global allocator.** The synthetic 2-hour fragmented MP4 plus mfra is GENERATED by
  its source on demand. The ftyp / moov come from the writer; each moof is rebuilt from its fragment index; the mfra is
  generated; payload bytes are a function of the offset. It is never materialised, and the source holds only fragment
  offsets.
  - At 1, 8 and 32 Mb/s (file lengths 0.9 / 7.2 / 28.8 GB), measure `open_indexed_at` + `load_at` mid + 500
    `try_next_packet`. The peak above the index is equal across the three lengths, within 32 KiB.
  - The test prints the reads and bytes for open, for a seek and for 1 s of playback: the section 4 table, measured.
  - Progressive (the writer's 2-hour file): the held heap equals the table plus 32 KiB at most, and no allocation ever
    reaches the file's length.
  - **Go-red:** a `Fetch` that reads the whole file into the window.
- **audio_core** (commit 5): `open_demuxed` over an `At` demuxer equals over `Mem`, PCM block by block (AAC-in-MP4,
  MP3-in-MP4, Opus / Vorbis WebM, PCM WAV). Go-red: an off-by-one unit offset.
- **stria** (commit 6): a reel opened by `add_file` renders the same frames and audio as `add(bytes)`, by name on the
  existing render KATs' fixtures written to a fresh test-created dir. A file truncated under an open reel gives a named
  `Demux` refusal, never a panic. Go-red: `FileAt` returning `Ok(0)` mid-file.
- **NO_STD per commit:** `cargo check -p demux_core` (and `-p audio_core` in commit 5) rc 0; go-red is a temporary
  `use std::time::Instant;` in at.rs, rc != 0 (sha256 of the file before and after).
- **R143:** by-name tests and the touched binaries while building; the full suites of demux_core, audio_core,
  gneiss_pal and stria ONCE at the last commit; `./arroyo gates` and ledger-check (RED count before and after) at each
  commit.

## 7. Commit split (each leaves demux_core and every dependent's pinned outputs byte-identical; one SR id each)
1. **SR1422 DEMUX-LYING:** spans_lying.rs plus the checked arithmetic and allocation bounds on today's slice path.
2. **SR1423 DEMUX-READAT:** at.rs (contract, `Mem`, `read_exact`, `Fetch`), `Store`, `Error::Read` (plus the gneiss_pal
   and audio_core arms), the MP4 opens over `Fetch` (`open_at` / `open_partial_at` / `open_indexed_at`), spans.rs with
   the MP4 fixtures.
3. **SR1424 DEMUX-READAT-MKV:** Matroska and WAV over `Fetch`, `open_wav*_at`; spans.rs gains them and the m4a files.
4. **SR1425 DEMUX-READ-SAMPLE:** the payload API, the cursor window, the internal reads, spans_heap.rs.
5. **SR1426 DEMUX-READ-SPANS-AUDIO:** audio_core's door over the reads.
6. **SR1427 DEMUX-READ-SPANS-HOST:** stria `FileAt`, `Sources` / face lines, decode_swap; the BP-handlers-6 clause; the
   evidence and the bench note.

NOT built here: DEMUX-READ-TABLE (the 56 B per sample table; `Store` / `Fetch` do not touch `Sample` or `order`, so
that arc swaps the table under the same opens); any writer or decoder change; the kernel; user-stria (the bench's,
per the note).
- **Owed, proposed:**
  - DEMUX-READ-SPANS-PLAYER: Stria's `media.rs:296,329` / `media_bus.rs:178` Player still reads whole;
  - DEMUX-READ-SPANS-KERNEL: vplay / player `read_all` (the bench's).
