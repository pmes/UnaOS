# STRIAEXPORT-FIT (SR1459-SR1462): one question before the first byte

MEASURE: PASS (coordinator). Rulings:
- (a) the O(1) rule lives in a zero-dependency leaf;
- (b) rustix "fs" for statvfs in stria;
- (c) a full volume removes what the export wrote, crash-safe included, and says how much;
- (d) the override word is `skip-space-check`.

Conditions C1-C10 apply.

## The rule

- **One question, asked in one place:** export_core's `fit::check(&Size, &dyn Room)`. Every Stria export asks it,
  through `export_core::words`, before its first byte and before its directory exists.
  - The face supplies the volume's facts through `Room`: free bytes, the file system's charges, and the place a
    person pastes after `amber usage`.
  - The comparison is fit_core's `verdict`, the same rule usage_core's fit check calls.
- **`Size` keeps three kinds of figure apart:**
  - **exact:** a WAV; raw / I420 / Y4M frames; `video.json`.
  - **likely:** an H.264 bitrate, AAC, PCM in the movie. It carries the measured margin and is said as "about".
  - **at_most:** PNG frames and a qp / crf H.264 stream. These bounds are proven against the encoders, and a loose
    bound never refuses.
- **The margin (C1, margin.md):** likely + 1 % + 0.5 byte a pixel of the picture + 4 KB.
  - **The proportional part:** the worst miss of a run long enough to converge is +0.64 % (60 s, 320x240, bframes 1,
    AAC). 1 % covers it.
  - **The pixel part:** a short export's first pictures overshoot by up to 0.41 byte a pixel (0.2 s, 1280x720,
    bframes 3: +378,704 B). Half a byte covers it, and 0.4 does not.
  - **The fixed part:** the sound's frame granularity and the movie's own boxes on a short run. It is 4 KB.
  - **The go-reds (tests/fit.rs `OVER`):** the floor at 0.4 byte a pixel, or no proportional part, each leaves a
    measured run uncovered.
- **The answers:**
  - **Fits with room** (at least 64 MiB, or a tenth of the need, is left): nothing is said (C4).
  - **Tight:** one line, and the export starts.
  - **Only the loose bound does not fit:** "may not fit", and the export starts.
  - **The firm need does not fit:** refused, nothing written, no directory made. It names the need, the free space
    and the shortfall in fit_core's units (Amber's words), and points at `amber usage <place>`. `skip-space-check`
    starts it anyway, and is the only way past the check (C2: no environment seam).
  - **Free space not read:** nothing is said, and the export starts (C3).
- **Asked at the start only.** The verb asks, and a queued request asks again when it starts (C7). The check is not
  repeated during the run.
- **A volume that fills during the run** is handled by the one stop rule: WriteFailed removes everything this
  export wrote, the crash-safe movie included (R139). The refusal says "<size> had been written and was removed;
  nothing was left". The words never say "safe", and the crash-safe help promises interruption only.

## Bounds (C5)

- **PNG:** `PngEncoder::encoded_bound(w, h, bpp)` lives with the encoder and is derived from its structure:
  - the Sub-filtered bytes;
  - ONE fixed-Huffman block, at most 9 bits a byte (a literal 144..=255);
  - the zlib framing;
  - 12 bytes per IDAT chunk of at most CHUNK bytes;
  - the signature, IHDR and IEND.

  It is proven on adversarial pictures (every filtered byte a random 9-bit literal), on noise and on flat pictures.
  It is EXACTLY tight at 1x1 and 2x2 (1.0000) and 0.998 at 320x240.

  Finding: `PngEncoder::encoded_len` (the old stored-writer size, "the bound a refusal quotes") is NOT an upper bound
  of SHOTZIP's output; the worst picture exceeds it (`striaexportfit_png_stored_size_is_not_a_bound`). Its callers
  are untouched (no kernel line). Owed: PNG-ENCODED-LEN-BOUND.
- **H.264 at qp / crf:** `fit::h264_frame_bound(w, h)` is twice the macroblock-padded I420 size plus 1 KB a picture.
  Every picture an IDR, on noise at QP 16 (the encoder's floor; it has no I_PCM), reaches at most 0.39 of it
  (320x240: 90,784 B against 231,424).

## The leaf (ruling a)

`unaos/libs/fs/fit_core`. It is a no_std, `forbid(unsafe_code)` crate with zero dependencies. Its name:
- `*_core` is the tree's name for a no_std leaf;
- "fit" is R141's word for the check.

It holds:
- `Costs`, `Need` and `Verdict`;
- `need_blocks`, `verdict` and `verdict_words`;
- `size`, `blocks` and `FREE_NOT_READ`.

usage_core re-exports every item at its old path, and its `fit` / `fit_words` call the leaf. The proof that nothing
moved for amber: usage_core, amber_bytes and matrix pass 119 / 0 with zero test edits. Their tests pin the sentences
byte for byte. export_core depends on the leaf only.

## The host volume (ruling b, C3)

amber's host face reads no free space today (its S2), so the one reader is stria's HostRoom over rustix's safe
`fs::statvfs`.
- It looks at the nearest EXISTING ancestor of the destination, found by `metadata` (which follows symlinks: an
  ancestor that is a symlink to another volume is checked on the volume the bytes land on), and creates nothing.
- Free space is `f_bavail * f_frsize`, the space an unprivileged person may write.
- A destination that resolves to nothing gives "free space not read", never a refusal.
- Quotas and the FAT32 per-file limit are not visible to statvfs. Owed: EXPORT-FIT-QUOTA and EXPORT-FIT-FILE-LIMIT.

## Commits

- **SR1459:** fit_core (the leaf), usage_core onto it, export_core `fit` (Room, Size, check, sentences, margin,
  bounds), pixel_core `encoded_bound`, the stop rule's words (ruling c), the measure as `#[ignore]` tests, this
  evidence.
- **SR1460:** stria + nle:
  - HostRoom; the check before any directory on both roads and at a queued start;
  - the `skip-space-check` row;
  - HostFiles' `len`;
  - the CLI's export fn takes `&dyn Room`.
- **SR1461:** pass 1 through Discard. No pass1 folder is made, and the output is byte-identical.
- **SR1462:** for-peter.md regenerated, bench notes, the ledger, the one final run.
