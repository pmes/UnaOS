# Joining exec-demuxsize (round 5) with 5471bbbde (exec-benchowed)

**INCOMPLETE: this note covers eleven of the twenty files that conflict, and following it loses part of SR1581. The join with 5471bbbde needs its own builder and review.**

Read from `git merge-file` of each file against the merge base 544e84121. No merge was made and nothing here was compiled joined.
a656c0a5a (exec-rmbp-benchjoin) had the same conflicts at 812e2d164. "Ours" is exec-demuxsize, "theirs" is 5471bbbde.

**The rule: "keep both" is right in aac/mod.rs. In demux_core the two sides limit the same thing in two ways, and ours wins.**
Theirs (STRIATABLECAP, SR1580) refuses a sample table above 256 MiB. Ours (SR10602, SR10603) does not hold such a table: past
65,536 samples no byte backs, or when the table is too big to expand, the open goes to the paged one. Theirs answers
`TooBig { what: "sample table" }`, which our `spills` does not know, so with both in place a long film is refused where it now plays.

What theirs has besides that cap, and must be kept: SR1681 (a Cluster's walk reads about the file once), SR1644 (`Demuxer::lead`),
SR1680 / SR1698 / SR1699 / SR1830 (HEIF), SR1581 / SR1582 (sound: lying paddings, stripped prefixes, damaged Vorbis packets).

| File (conflicts) | Who wins | How |
|---|---|---|
| audio_core `aac/mod.rs` (2) | both | Our `units.get(..)?` with their `saturating_add`. Text below. |
| audio_core `container.rs` (8) | both, by hand | See below. |
| demux_core `at.rs` (9) | ours, plus SR1681 | Keep our `OpenOptions` (`run_max`, `by_cluster`, `whole_max`, `window_max`), `Fetch::{run_max, spent}` and `source(src, opts)` with two arguments. Drop `table_max`, `TABLE_CAP`, `Fetch::room`. Add their `walk: Option<usize>` (`None` in `slice` and `source`), `WALK_START`, `WALK_GROWS`, `BLOCK_HEAD`, `REFILL_LOOK`, `walk_cluster()`, the `refill` rule in `get` and the shared read-ahead in `try_next_packet`. Our `peek` must leave `walk` alone as it leaves the window. `first_sample` over a source: ours (`first_of_span`). |
| demux_core `lib.rs` (17) | ours | Every `source(.., held)` loses its third argument; `read_span` and `read_cluster` keep `room: &mut Room`. Drop their `struct Room`, `SAMPLE_TABLE`, `is_table_cap`, `set_table_max`. Add `mod lead;` and, at the top of our `merge`, their shortcut for one track (wrapped in `Ok`). |
| demux_core `mkv.rs` (12) | ours, plus `Until` | Take their `Until` in place of `peek: Option<&[usize]>`, `Spans::states()`, `lead()`, `f.walk_cluster()` and the two asks of `block_at` (`BLOCK_HEAD`, then `PEEK`). Every one of them also takes our `room: &mut Room`, and `block` returns our `Result<Option<usize>, Error>`. Keep our `room.lace`, `table_room`, `grow` and `room.read`; drop `room.take`. |
| demux_core `lead.rs` (new, theirs) | theirs | `source(self.store.src(), &self.opts)`, and `mkv::lead(.., &mut self.fresh_room())`. |
| demux_core `mp4.rs` (16) | ours | All sixteen. Drop `stated_table`, `stated_runs`, `held`: our `Room` counts over every track and fragment before it allocates. |
| demux_core `table_at.rs` (2) | ours | A paged table is not held, so nothing is refused there. |
| demux_core `walk.rs` (2), `facts.rs` (1) | ours | Two-argument `source`. In `walk.rs` drop the `is_table_cap` arm. |
| demux_core `wav.rs` (1) | ours | `grow` is fallible and the count is bounded by the bytes there are. |
| demux_core `heif.rs` (3) | both | Their `data_at(src, item, most)` with our total check: `most` is never above the file's length. `locate(file_len, ..)` from theirs, `by_id.get(&item_id)` from ours (the linear `find` is the quadratic walk of SR2062). |
| demux_core `tests/spans_lying.rs` (0) | both | Merges by itself. |

## aac/mod.rs

    match units.get(0)? { Some((o, l)) if o as u64 <= data.len() => {
        let end = o.saturating_add(l).min(data.len() as usize);

and in `block`:

    let Some((off, len)) = self.units.get(self.next)? else { return Ok(false) };
    let end = off.saturating_add(len).min(self.data.len() as usize);

## container.rs

Here `MkvTrack` is an enum: `List(MkvList)`, the listed packets, and `Clusters(ByCluster)`, the player's, which lists none.

- Their new `MkvTrack` body (prefix in `buf`, `borrow`, `load`, `bytes`, `LYING`, `due`) becomes our `MkvList`.
- `ByCluster` already puts the stripped prefix in front (`try_packet_at`). It needs the other two rules by hand:
  a padding longer than its packet gives an empty packet (`LYING`) and is not counted, in `packet`, `meet` and `length`;
  `due()` is the packet's length in `Met`, which the queue must then carry.
- `len_of`: keep our `Fn(packet, previous packet)`. Their closure remembers the last block size in a `Cell`, which is wrong after a seek.
  For SR1581 give a packet that states no size the size of the one before it.
- `MkvVorbis`: their `primed` and silence for a damaged packet, over our `seek_overlap`. `ns_to`: theirs (capped).
- `open_mp4`'s `scaled`, and the prefix in `PcmSource::new`: theirs. `MkvPcm` counts the prefix already.
- **Not cured by either side alone:** until the second point is done, the player's Matroska sound does not have SR1581.

## Tests

- `demux_core/tests/table_cap.rs` tests the cap that goes. Drop the file with it, and `table_max` in `tests/spans_src/mod.rs`; say so in
  SR1580's row. What it guards (a stated count allocates nothing first) is held by `tests/demuxsize.rs`.
- `tests/walk_reads.rs`, `tests/lead.rs`, `audio_core/tests/{bad_packet,hostile_lengths,stripped_sound}.rs`: keep. Run the last three
  over a `by_cluster` open too.
- `audio_core/tests/mkv_long.rs` and `demux_core/tests/{by_cluster,by_fragment}.rs` must pass unchanged. Reads a seek should fall with SR1681.
