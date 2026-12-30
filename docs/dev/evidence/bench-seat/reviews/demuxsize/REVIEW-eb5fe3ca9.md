# REVIEW: exec-demuxsize, 2784ecb04..eb5fe3ca9 (round 8)

By reading only. Nothing was built or run; the builder's figures are quoted, not repeated. All code was read by sha. Line numbers are at
eb5fe3ca9. `lib.rs`, `mkv.rs`, `at.rs` = unaos/libs/media/demux_core/src, `container.rs` = unaos/libs/media/audio_core/src,
`main.rs`, `media.rs`, `ahead.rs`, `edl/` = unaos/crates/user-stria/src.

## Verdict

**Yes. eb5fe3ca9 may replace 2784ecb04 as the final tip of this branch, to push and to merge into the tree that boots on real hardware.**

- The kernel's road did not change. What is left is in ring 3. I found no loop without an end and no new panic in shipped code.
- One thing asked for is NOT met: a joined second recording of another kind can show wrong pictures or play noise (D45). It is
  memory-safe by reading, and it needs a file somebody joined with `cat`. I do not hold the merge for it. It is the first job after it.
- Second job: D46, the late-sound search is made twice at the open, with the window standing still.

## 1. The kernel's road

unaos/crates/kernel calls only `mime::mime_of`, `mime::iso_box_header`, `mime::iso_mime` and `probe` (fs/filetype.rs:81, :97, :468, :488, :534),
and beside them `audio_core::mime_of` and `route` (:84, :101, :535); mime.rs, read.rs, mp4.rs, audio_core/src/lib.rs and the kernel are not in
the diff, and `probe`, `each`, `first`, `box_at`, `box_head`, `read_id`, `read_vint`, `UNKNOWN`, `ID_EBML`, `Format`, `TrackKind`, `Error` and
`Why`, cut out of both shas by me, have equal md5 sums: **no line, constant, type or helper on that road changed.**

(The mixer also uses `audio_core::resample::Sinc`; that file is not in the diff.)

## 2. D38 to D44

| | State | Where, and what is left |
|---|---|---|
| D38 | closed for recordings of one kind | mkv.rs:1834 `joins` at the open, lib.rs:1452 `joined` in play, mkv.rs:1139 `join`. Another kind: D45 |
| D39 | closed | mkv.rs:1323 `false_time`, :1804 `put_right`; container.rs:1203 `goes_on` |
| D40 | closed | container.rs, `look`: the lateness is held against the first one, so small holes add up and are filled at 0.1 s |
| D41 | closed | the sums of places named there are saturating now |
| D42 | closed | edl/source.rs `failed`, `sound_failed` give `Error::Room`; edl/play.rs:200 says EDIT_ROOM. See section 6 for the merge |
| D43 | closed | container.rs `head`: 8 bytes are kept, not the packet; `next_packet` hands the buffer on |
| D44 | closed | mkv.rs:1491 `missed`: the stated length decides; with none stated, 64 KiB to 1 MiB |

### D38 with a second part of another kind

The second head's Info and Tracks are never read. `load_cluster` uses the first one's track numbers, tick, codecs and headers for every byte.

| Second part differs in | What happens, by reading |
|---|---|
| Picture size, VP8 or VP9 | the size is in the frame. The decoder takes it and the picture is scaled to the window. Good |
| Picture size, or encoder settings, H.264 | the size and settings are in the unread header. Slices are read with the first one's. An error if lucky, else a wrong picture on screen |
| Codec of the pictures | mostly an ordinary error for each packet; the last picture stands |
| Codec or sample form of the sound | PCM first: any packet's bytes are played as samples (container.rs:1317), which is loud noise. Opus: may be noise |
| Track numbers swapped | pictures go to the sound's decoder: as above |
| Sample rate, tick | wrong speed |

The packets themselves stay inside the file and are asked for fallibly, so demux_core and audio_core do not panic. The picture decoders' own
safety on foreign packets I did not read. It is the same exposure as damage inside a Block.

## 3. D39's deviation: gaps that are borne out are filled in full

**The deviation is right.** The pictures stand at the later times. A cap of 5 s there would put the sound ahead of them for the rest of the film.

- How a Cluster's leap (over 5 s) is borne out: the next one and up to three after it are asked (`AHEAD`, mkv.rs:1115). If one of them falls back to the old
  time, the leap is false. If none does, it is believed.
- How a sound's leap is borne out: ONE later Block, not more than 1 s before it, and the place reached may not lie more than 5 s past the
  sound's length (container.rs:1203). Else 5 s, and FILM_SKIPPED is said.
- A hostile file can do it: write every later time 24 h on, and state or show that length. The film then has a 24 h hole.
- The cost is a count. No buffer is sized by it; a block is at most 4,096 frames; at most 24 h between two seeks (`QUIET_MAX_S`). No list grows.
- A seek over the hole goes by the Clusters' times, by halves. It does not play or read the silence.
- So the worst is a film that is mostly silence. An export of it is as long as it says it is, as for any long film.
- Small gap in the rule: silence up to a Cluster with no sound (`Later`, container.rs:1133) is not held against the length and is not taken back if
  that time was false. It needs several false Clusters in a row. The next seek puts it right.

## 4. The open of a late sound

- **Which files:** only those whose sound begins after the first 64 Clusters, or never (`FIRST_CLUSTERS`). With Cues and without alike: the Cues do not
  save it. A sound in the first Cluster costs one Cluster, as before.
- **Better than before:** round 7 read such a film up to its sound (about 2.2 GB for the test's film, my sum). The 33 MB of the last review was
  another case, a sound that ends early.
- **Where the bytes go:** most of the 151 MB is the plain walk over the first 64 Clusters (64 x 2.08 MB = 133 MB in the test film). The halving is cheap.
- **It is done twice, on the window's thread:** D46.
- **Hostile file:** each search ends, but not cheaply: D47.
- **Cheaper ways, in this order:**
  1. Hand the first time found by audio_core's open to `Sound::beside`, or remember it in the `Demuxer`. Halves the cost, a few lines.
  2. Walk 8 Clusters, not 64, before the film's end and the places between are asked.
  3. Use a Cue of the sound's own track when there is one.
  4. Open the pictures first and look for the sound when it is first played. The best for the person, but a larger change: the sound's length and
     the words for a missing sound are now made at the open.

## 5. Findings

### D45. A joined recording of another kind is fed to the first one's decoders. Severity: medium
- Where: mkv.rs:1834 and :1139, lib.rs:1452; heads found by `recording` (mkv.rs:1387), which looks at the ids only. Queued as MKVJOINKINDS.
- Input 1: two H.264 films from ffmpeg, 1920x1080 and 1280x720 (or the same size and other encoder settings), joined with `cat`. The second one's
  slices are read by the first one's parameter sets. Wrong pictures can be shown.
- Input 2: a film with 16-bit PCM and one with Opus, joined. Opus bytes are played as samples: noise at full volume.
- At 2784ecb04 a second part behind a Segment that states its size was never reached, and pictures of the other kind were dropped by their time.
  So this round makes it visible.
- Cure, small: when a head is met, compare its Tracks (number, codec, private data, size, rate) and its TimestampScale with the first one's. If they differ, end the
  film there and say so. Playing it properly can wait.

### D46. The search for a late sound is made twice, while the window stands still. Severity: medium
- Where: container.rs:957 (`ByCluster::new`) and again media.rs:689 (`Sound::beside`); `first_pts` (table_at.rs:1516) remembers nothing. An edit does the
  same: edl/source.rs:254 and :262, and once more each time a clip's sound is opened (`open_audio`).
- Input: the builder's own 4.49 GB film, sound from 1 h 30 min on. By the builder's numbers one search and the sound's open together: 311 MB (Cues), 329 MB (none),
  497 MB (Clusters of no size). At 20 MB/s: about 16, 16 and 25 seconds, not twelve.
- `Session::open` runs on the program's own thread (main.rs:1239). The window says "opening..." and answers nothing until it is done.
- The figures in sites.txt are true for what they name, but leave the second search out.
- Cure: number 1 of section 4.

### D47. A made file can make that search read a big Cluster some 40 times. Severity: low
- Where: lib.rs:1914 to :1933. Each of the 16 places and each halving loads a whole Cluster anew, though it is the one just read.
- Input: 64 tiny Clusters without sound, one Cluster of 2 GB filled with 30 KB Voids and a few pictures, and a last Cluster with the sound at a time near 2^63 ns.
  About 25 halvings and 15 places fall into the big one: some 80 GB read before the open answers, twice (D46). It ends; the window is dead for hours.
- Cure: when the Cluster found is the one already in hand, do not load it again; and stop halving when no Cluster lies between the two.

### D48. A large stated gap between two Clusters is now read whole. Severity: low
- Where: lib.rs:1410 to `head_in` (mkv.rs:1363). `next_visit` steps over an element by its size; `head_in` then reads every byte between, 32 KiB a turn.
- Input: a film with a 4 GB Void (or attachment) between two Clusters. It played on at once before; now 4 GB are read there, by the pictures' reader and again by the
  sound's, and again each time that place is played.
- Cure: go from element to element by their sizes as `step` does, and scan only damaged bytes.

### D49. Two of the new tests can pass without testing. Severity: low
- audio_core tests/mkv_long.rs, `places_do_not_wrap`: `let Ok(..) = by_cluster(..) else { continue }`. If both files were refused, nothing is tested.
- demux_core tests/by_cluster.rs, `a_tail_behind_a_whole_film_is_no_damage`: the last assert is `hurt(&d) || !duration`, always true with no Duration.
- Missing: a joined second part of another kind (D45); `Sound::beside`, which nothing has run.

## 6. Loops, sums, panics

| Loop | What ends it |
|---|---|
| `head_time` mkv.rs:1294 | forward inside 40 bytes; an element is 2 bytes at least |
| `false_time` :1323 | 4 turns |
| `head_in` :1363 | at least 1 byte forward a turn, 32 KiB less 3 as a rule; each hit costs at most 5 heads |
| `recording` :1387 | 4 turns |
| `joins` :1834 | 64 heads, each behind the last; or 7 probes and halvings, 128 turns at most, over ever smaller stretches |
| `first_by_cluster` lib.rs:1924 | `mid` lies strictly between; the way halves each turn, whatever the file answers: at most 63 turns |
| `goes_on` container.rs:1221 | 256 packets, kept and played afterwards |
| `look`, sound passed over | each turn uses up a packet of the file; only while `given` lasts, and `given` is silence already played |

- After a silence of 5 s that was not borne out, the same packet comes again with the lateness kept (`b.late`), so it is not asked twice.
- At most 16,384 joins are kept, 16 bytes each, asked fallibly. Without room the times simply do not move on.
- New sums are saturating, checked, or in i128. `join` casts an i128 back to u64; a wrong time for a made file, no panic.
- Added in shipped code: no `unsafe`, `unwrap()`, `expect(`, `panic!`, `assert` or `unreachable!`. The new index uses (`lz.visits[k]`, `lz.spans[k - 1]`, `met[met.len() - 1]`,
  the slices by `counts`) are held by what stands before them.
- The other new tests are real: they compare packets, times and samples, and count bytes.

## 7. user-stria and the coming merge

- Small: edl/source.rs (`failed`, `sound_failed` and their five uses), one line of main.rs, media.rs (`beside`, `lead`, `quiet`).
- `git merge-tree` against 90e728f4a gives the same six files as before. My count of conflicts for 2784ecb04 is 45 with LEDGER.md (44 without it), and 46 now (45): **one more**, in
  edl/source.rs, `open_video`. main.rs stays at 23, edl/play.rs at 7, ahead.rs at 2, poster.rs at 5. media.rs joins by itself, and so does the `beside` line.
- For that one conflict take the other side (`self.clip(..)`), then **carry D42 over by hand**: in the joined file the seek of a clip (about line 570) still says
  `Error::Demux` for every cause. git shows no conflict there.

## 8. Guarded files

player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs: none in 48f9cd707..eb5fe3ca9.

## Not read

- The picture and sound decoders on foreign packets (h264_core only by its function names); so D45's "wrong picture" is by the format, not by a run.
- Parts of demux_core and audio_core outside the delta, but for the by-Cluster open, seek and `Fetch`. type_core and pixel_core.
- ahead.rs past line 300, the exporter, face/, selftest.rs, poster.rs. Of exec-codecsize only the conflicts.
- No figure was measured. No merge was made; `git merge-tree` wrote loose objects only.
