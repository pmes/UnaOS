# Review of exec-benchowed, 1b81dd48c..5471bbbde

All of this is by reading, by sha, in UnaOS-rmbp. Nothing was built or run by the reviewer. Numbers of a run are the builder's
(exec/scratch/benchowed/final-5471bbbde).

**Verdict: the HOLD is lifted. 5471bbbde may go to the remote.** B15 is closed. No new finding blocks. B22 to B29 can be queued.

## 1. B15 and B16 (audio_core)

**B15: closed.** container.rs:206-217, :235-250, :361.
- `own` comes from the packet's own bytes: Opus 5,760 at most (opus/decoder.rs:85), Vorbis half the larger block, 4,096 at most
  (vorbis/mod.rs:276 holds blocks to 64..8192 and refuses rate 0).
- `pad > own` marks the packet LYING and adds `own`; else `own - pad`. So `starts` never goes down, `due()` cannot underflow and is
  exactly `own`. A LYING packet is given empty with discard 0. Vorbis plays silence for `own`; Opus conceals `own`.
- `ns_to` is 128 bits wide and capped. A negative padding is 0 already in demux_core/src/mkv.rs:490.
- CodecDelay: 128 bits (opus/mod.rs:211). MP4 edit: 128 bits, capped, both divisors non-zero (container.rs:101-111). Seeks and trims:
  saturating (opus/mod.rs:248; aac/mod.rs:376, :411, :425).

**B16: closed for Opus and Vorbis** (container.rs:196-231): the prefix is in `buf` once; each load truncates to it. PCM: see B22.

**The rest of container.rs, opus/mod.rs, aac/mod.rs.** Sizes and offsets are held to the file's length at the open (demux_core lib.rs:383-388;
a partial open drops samples past the end). Lacing sums are checked (mkv.rs:609). `xiph_split` cannot overflow. Fixed, Xiph and EBML laces
of no bytes are held by `room`. An unknown-size cluster ends at the next Segment child. What is left is B22 to B25.

**Real files.** Opus with end padding inside its last packet: same samples, same stated length. Stripping of a normal size: same. Gapless AAC:
the same formula, only wider. Changed on purpose: a padding inside the sound now counts in the index too, as it always did in the playing;
a truly empty Opus packet is one of 20 ms, no longer of 120 ms. A padding longer than its packet: B24.

**The three tests on the old code, by their own logic.** All three fail. Padding: "one sample more" on the last packet overflows (Vorbis) or
states and plays too little (Opus). Prefix: 1.3 GB asked for against a limit of 16 MB, and 64 KiB + 1 opens. Delay: `delay * 48` and
`mt * rate` overflow in a dev build. The third is weak for MP4: it asserts nothing about the length stated (B23).

## 2. B17 to B21

- **B17: closed.** arroyo:15313-15316, test-count.py:164-166. `--skip NAME` alone keeps the default folder. `--skip` with no name, `--skip=X`,
  `--help`, `-- X`, a second word: refused, exit 2. A lone word is a folder and the run is whole. Only `--skip NAME` makes a smaller run; it
  matches any part of a name, as libtest does, and what it leaves out is in not_run.
- Exit 0 with cargo failed, a binary dead or nothing printed: not found. Each is NO COUNT, exit 2 (:117, :132, :195, :214).
- **B18: closed.** Colour, quiet and verbose are set (:55, :171, :234). A crate with no `Running` line is NO COUNT unless cargo's metadata
  says it has no test target. `no_tests` itself is counted, not established. I searched the tree by sha: the 11 crates named are exactly the
  workspace members with no `#[test]` in any .rs file. So nothing is hidden today. See B28.
- **The skip of public_api_anthropic_com** is in the total: one not_run, as `vein_ring3::(filtered 1): left out by the command`. Its name is
  lost there. See B28.
- **B19: closed for the places named**, but for B26.
- **B20: closed as a record.** QUEUE TRASH-INDEX-NOT-WHOLE and SR10588 say it in full. The code is unchanged.
- **B21: closed** (LAWS, kernel tests), but for the missing time limit, which is written nowhere (B28).

## 3. New findings

**B22. LOW. The 64 KiB bound on a stripped prefix is not on the PCM door.** container.rs:456-475 and :485.
`PcmSource::new` has no check, and `block` builds prefix + payload anew for each packet.
Input: Matroska, A_PCM/INT/LIT, 8 bit, one channel, a 10 MB prefix, 700,000 empty blocks. The open is quick. Each block then takes 10 MB
plus 40 MB of floats, and the length stated is 7 x 10^12 frames. The work goes with the sound played, so it is no hang at open. SR1582 in the
ledger says "one above 64 KiB is refused" with no exception. It also still says packets are read by `try_packet_at`; now only PCM is.
Cure: the same check in `PcmSource::new`.

**B23. LOW. An MP4 can state a length its packets cannot fill.** aac/mod.rs:377, `total.or(..)`.
Input: m01.m4a with an edit segment of u64::MAX: `info.frames` is near 2^64 where a few seconds are there. I found no allocation sized by it.
Users: the kernel's `stated_ok` line (hda_play.rs:1046) says no; `SeekPoint::landed_ms` (lib.rs:236) multiplies by 1000 unchecked, which
`Decoder::seek` cannot reach but `seek_sample` can. Cure: the smaller of `total` and what the units hold less the skip.

**B24. LOW. A padding a little longer than its packet now adds sound where it cut it.** container.rs:212.
Input: Opus, last packet 20 ms, DiscardPadding 20.02 ms, or a muxer that puts an end trim of two packets on the last block. Before, the last
packet was cut whole. Now 20 ms of concealed sound is played and counted. libs/gneiss_pal/src/dsp/audio_track.rs:209-212 (Stria's track
decoder on the host) still cuts it whole, so the two roads differ. Whether a real muxer writes this I did not establish.
Also: a Vorbis FIRST packet has `own` 0, so any padding on it makes it LYING; the second packet then plays as silence.

**B25. LOW. Two overflows of the same family are left; both stop a dev build only.**
- opus/mod.rs:109 and :114-116: `g as i64 - decoded` with an Ogg granule of 0x8000000000000000 (valid CRC) on the first audio page. Release
  wraps and only the length is wrong.
- libs/gneiss_pal/src/dsp/audio_track.rs:110 and :194: CodecDelay 0x8000000000000000 becomes i64::MIN and is subtracted. The cure in
  audio_core does not reach this road. Not a changed file.
Both are older than this branch. SR1581's "the rest of the road" names neither.

**B26. LOW. Three places where a fault can still read NOT RUN.**
- unaos/builder/src/main.rs:2880: the check looks in `KFONT_DIRS` and `kfont_tree_dirs`, the stager's own lists. If a folder drops out of
  `KFONT_DIRS`, DejaVu in it is NOT RUN, not failed.
- aether engine_tests.rs:9464-9467 and fonts/mod.rs:797-800: with no `fc-match`, None == None. A resolver that gives monospace for serif is
  then NOT RUN. The reason says "or is not here to ask", so a reader can see it.
- libs/text_host/src/lib.rs:453: `platform_fallback('H')` giving None is passed over in silence, on a machine with fonts too.
Sound: m4_oracle.rs:351 (own socket first; a refused handshake fails, and refused chains now fail), git_core http.rs:27 (python3 asked of
itself; a server that crashes fails), `has_font`, `has_font_with`, line.rs, raster.rs, quartzite text.rs.

**B27. LOW. Two queue rows name no owner.** docs/dev/QUEUE.md, HOST-TESTS-DISK and KERNEL-TESTS-NO-RUNNER. Both say what is wrong and what to
do well enough for a stranger. The other rows name one ("for the cloud", "the builder of the join") and can be acted on.

**B28. LOW. Small gaps in the counter and its record.**
- docs/dev/evidence/benchowed/host-tests.txt has no total and does not say `--skip public_api_anthropic_com` was used. The total is only in
  scratch: passed=14002 not_run=561 failed=10 crates=137 no_tests=11.
- `no_tests` does not fail when such a crate has a `#[test]` in its folder, though `crates()` has that list at hand (test-count.py:155, :207).
  Input: a crate whose only tests are behind a new feature not in FEATURES counts 0/0/0, is named, exit 0.
- RUST_TEST_NOCAPTURE=1 in the environment: the old SKIP words are no longer tied to a test (:109), and such a test counts as passed.
- No time limit, as before.

**B29. TRIVIAL.** builder/src/main.rs:2878: the doc comment of `fonts_stage_with_licences` now stands on the helper put in front of it.

## 4. LAWS

docs/dev/LAWS.md:477 is in the file's form (rule, date, id, enforcer), has no quote of the owner, and says what the verb cannot see. By reading
it is true. One nuance: "refuses a folder with a #[test] that no run reaches" has one exception by name, the kernel, in NOT_HOST.

## 5. Guarded code, 22fa1d18f..5471bbbde

quartzite: src/lib.rs (a `#[cfg(test)]` module), src/text.rs (inside `mod tests`), tests/surface_gtk.rs. Test code only. bandy, una-abi,
player.rs, keymap.rs, xhci/mod.rs, video/text.rs: no change.

## 6. What is not test code in the 28 files

| file | behaviour |
|---|---|
| audio_core/src/container.rs:101-111, :164-263, :286-308, :361 | changes, as in section 1 |
| audio_core/src/opus/mod.rs:179-181, :211, :226-231, :248 | changes: empty packet, concealed length, wide delay |
| audio_core/src/aac/mod.rs:364, :376, :393, :411, :425 | only for numbers that overflowed |
| unaos/arroyo:15307-15317 | arguments of host-tests |
| unaos/scripts/test-count.py | arguments, cargo settings, no debuginfo, `no_tests` |
| unaos/libs/test_fetch.rs | helpers of the tests (`font_here`, `has_font`, `has_font_with`, `fc_match`) |
| docs: LAWS, LEDGER, QUEUE, host-tests.txt | records |

builder/src/main.rs, text_host/src, aether/src and quartzite/src: hunks inside test modules only.

## Not read

The Vorbis decoder beyond `parse_ident`, the head of `Setup::parse`, `packet_blocksize` and the head of `decode`; SILK and CELT; AAC's
decoder.rs and sbr.rs; mp3, flac, wav, aiff; demux_core beyond the block, track, edit and open code named; `room`'s own bound; the paged
tables; the rest of aether's tests outside the hunks; the per-crate logs of the run beyond its total, its failed names and its filtered line;
whether the ten failures fail alike on 22fa1d18f (the builder says so).
