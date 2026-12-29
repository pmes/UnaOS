# SIZEREAD: a number of the file that sizes a buffer, a loop, an index or a sum

A read of the media and file readers at 042fd5a6d for the shape of the bench's B15 and B16, with tests. No product code is changed.
Every fault below is an ignored test naming its row. A test builds the file from bytes and reads it in a child process under a memory
ceiling and a clock (`unaos/libs/media/demux_core/tests/sizes_kit/mod.rs`), so an abort or a hang is a red line and nothing else.

Run: `cargo test -p demux_core --test sizes_demux -- --ignored`. Red as committed: `demux-red-dev.txt` (13 of 13). With overflow checks off
and opt-level 3, which is how the kernel and the ring-3 programs are built (`--release`): `demux-red-release-like.txt` (12 of 13, the clap
product alone wraps quietly). "HANG" means stopped at 10 s; how long it would have run was not measured. No kernel was run: what a program
reaches is read from the source.

## demux_core

Places are under `unaos/libs/media/demux_core/src/`. "File" is the size the test builds, not a proven minimum.

| row | place | field | file | ceiling | what happens | test |
|---|---|---|---|---|---|---|
| SR2060 | mime.rs:125, sliced at :131-132 | 64-bit box size | 32 B | 16 MiB | panic, release too | a_box_size_that_wraps_is_not_a_slice |
| SR2061 | mp4.rs:964-1004 | trun sample_count | 256 B | 256 MiB | abort, asked 560,000,000 B | a_run_of_ten_million_empty_samples_is_refused |
| SR2061 | fragment.rs:150 (`frames_of`), mkv.rs:381 | ContentCompSettings, copied per lace | 276,310 B | 256 MiB | abort | a_stripped_prefix_is_not_multiplied_by_empty_laces |
| SR2061 | mp4.rs:1354-1362 (`qt_chapters`) | stsz count, stco offsets | 145,897 B | 256 MiB | abort | chapters_over_the_same_bytes_are_bounded |
| SR2062 | heif.rs:411-419 | iloc extent_count at offset and length size 0 | 52,144 B | 256 MiB | abort | extents_that_take_no_bytes_are_bounded |
| SR2062 | heif.rs:248-251 | iloc extents, each the whole file | 65,698 B | 256 MiB | abort | an_item_is_not_the_file_65535_times |
| SR2062 | heif.rs:527 | ipma associations | 5,226,466 B | 64 MiB | hang | a_property_is_not_copied_per_association |
| SR2063 | mp4.rs:770 | stsc count by stco count | 6,400,208 B | 64 MiB | hang | a_chunk_does_not_search_every_run |
| SR2063 | mkv.rs:497 | TrackEntry count by BlockGroup count | 2,600,062 B | 256 MiB | hang | a_block_group_does_not_list_every_track |
| SR2063 | wav.rs:96, :180 | ds64 table by chunk count | 3,000,048 B | 64 MiB | hang | a_ds64_table_is_not_read_per_chunk |
| SR2064 | vtt.rs:69 | cue hours | 29 B | 16 MiB | panic in dev, a wrong time in release | a_cue_of_endless_hours_is_not_a_time |
| SR2064 | fragment.rs:466 (also :678, :690, :722, :774, read, not tested) | Cluster Timestamp | 155 B | 16 MiB | panic in dev, a range that ends before it starts in release | a_frame_at_the_end_of_time_has_an_end |
| SR2064 | heif.rs:91 | clap offset denominator | (direct call) | 16 MiB | panic in dev only | a_clap_of_a_large_denominator_is_refused |

### SR2060: the 32 bytes, and the road into the kernel

```
00000010 66747970 69736f6d 00000000    size 16, ftyp, isom
00000001 6d6f6f76 ffffffff fffffff0    size 1 (64-bit size follows), moov, 2^64 - 16
```

At p = 16, `p + size` is 2^64, which wraps to 0. `0 > b.len()` is false, so `&b[32..0]` is taken: "slice index starts at 32 but ends at 0".

Since when: `git blame` gives every line of the walk (mime.rs:120-140) to d2683b2c7, 2026-10-05, the commit that brought `mime_of`.
`git log -S` finds no other commit. This clone is shallow; that commit is inside it.

As read in `unaos/crates/kernel/src/` (not run):

1. fs/filetype.rs:75 `sniff_strength` calls :76 `sniff_core`, whose :96 asks `type_core::container_head` (true: bytes 4..8 are `ftyp`), and
   :97 calls `demux_core::mime::mime_of` on the bytes. :81 calls it again for a head that is neither text nor known.
2. fs/filetype.rs:67 `sniff` calls `sniff_strength`. video/quarry/columns.rs:359 (`listing_mime`) calls `sniff` on the first 512 bytes of a
   file that has no stored type and an extension the table does not know: SHOWING THE FOLDER in Quarry is enough for such a file.
3. fs/filetype.rs:118 `type_of_in` reads the first 512 bytes (:132-133) and calls `sniff_strength` at :134, before the extension is asked.
   A file with no stored type and ANY name reaches it from: video/quarry/live.rs:742 (open), quarry/quicklook.rs:213 and :409,
   quarry/openwith.rs:47, quarry/dragdrop.rs:640, dock.rs:4646, dnd.rs:323 and :655, launcher.rs:926, player.rs:967, soundopeners.rs:73,
   drivers/hda_play.rs:1517, fs/attrfacts.rs:211.

The kernel's own `iso_walk` (filetype.rs:405) reads the same header with `checked_add` and is right.

Smallest cure: in `mime_of`, `(p as u64).checked_add(size)` and stop when there is none or when the end lies before `p + hdr`.
