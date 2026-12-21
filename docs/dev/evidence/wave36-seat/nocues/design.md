# NOCUES-VISITED (SR1534) + SR1510-PLAYER (SR1535) + NOCUES-EDITOR (SR1536) + PLAYER-OWED (SR1537) — design at 2ea60db62

Done without a design round: SR1532 LOADMIN 2ea60db62 (load_at before the first Cluster: plain 2 calls/65,536 B, was
13/167,936; 2 h 8 Mb/s 27/884,736). SR1533 FILE-DOOR next (test only).

## ALIGN
(a) Stria (CODEX §2 A/V): the Player (Aether's delegate) and the editor/export; both read media through demux_core.
(b) BP-shape-2 / BP-handlers-4 / R104: the capability (which Clusters of a cue-less Matroska are walked, what they hold,
a bounded walk) is ONE no_std core, demux_core (new module walk.rs, CHARTER line; lib.rs gains one field in `Lazy`).
Callers: the host handler (stria, through gneiss_pal's dsp::demux) and the ring-3 ELF / kernel (named below, untouched).
Face-only lines: stria holds the walking demuxer behind a std Mutex (Sources is shared with a running export by Arc),
decides WHEN to walk (Player tick, editor tick, export start) and how the wait is shown. No new dependency; no_std kept.
(c) BP-handlers-6 kept, its NOCUES clause extended in place; BP-handlers-14 kept (timeline_core untouched: no trait
widening, Q3); BP-handlers-4, BP-shape-2, BP-shape-10 kept. handlers.md stays 119 lines.
(d) LAWS §3, §4, §5 (go-red per claim, counts with sha), §8 R131.

## 1. The core (demux_core walk.rs; every other open answers as today)
- The RECORD (in `Lazy`, a cue-less lazy open only): the walked PREFIX, contiguous from the head's first Cluster: per
  Cluster (pos, end, Timestamp ns, first picture index) 32 B, and each video track's picture pts (i64) plus a keyframe
  bit, in Cluster order. Probe-found Clusters (seeks) stay in the visit list as positions only; they are not "walked".
- `Demuxer::walked(from_ns, to_ns) -> Walked { Whole | NotYet { at_ns } }`: Whole on every open but a cue-less lazy one;
  there Whole iff the prefix reaches past `to_ns` by one Cluster (reorder margin; the per-Cluster dts rule's own bound)
  or the Segment's end; else NotYet with the prefix's end. Never a partial answer.
- `Demuxer::walk(to_ns, loads) -> Result<Walked, Error>`: extends the prefix by at most `loads` Clusters
  (`mkv::next_visit` + `load_cluster`, the existing readers), recording each; resumable (the record is the state),
  cancellable (the caller stops calling; nothing is held between calls); the window and the cursor are untouched. A read
  fault is the answer (the Cluster is not recorded; asked again next call). A Cluster that will not validate ends the
  walk at that point, `index_trusted()` false (today's rule).
- `Demuxer::walked_times(track, from_ns, to_ns) -> Option<Vec<i64>>` (the record's pictures, Some only when Whole) and
  `walked_keys(track, ..)` (keyframe pts). `share()` carries the record (Clone), so a share answers as its master did.
- Memory on the 2-hour 8 Mb/s film walked whole: 7,200 Clusters x 32 B + 180,000 pictures x 8 B + bits = about 1.7 MB,
  the same at any bitrate (pictures, not bytes), against the whole walk's 30.2 MB table. Measured and pinned by the
  spans_heap counting allocator.

## 2. Stria's index arms on a cue-less lazy reel
- `picture_times_in`: Whole -> `walked_times` (memory, exact); NotYet -> the reel's walk is OWED, never None-as-grid: it
  answers None AND notes `not walked` on the reel (Q3's shape, `table_fault`'s twin, kept until the walk passes it); no
  render of that reel proceeds past the noted stretch (the run answers "not yet", `render::not_yet`, the live arm).
- `SetIndex::of`: the walked Clusters' keyframes read through a share (as an index open's points today); built and cached
  only when the reel's laid span is Whole; before that the run waits ("not yet").
- `video_pts` (the Player's ordinals): the record's pictures. `track_audio_bitrate` / info: `?` until walked whole (Q2).
- keyframe_ns / runs / seeks: unchanged, already exact (spans_nocues).

## 3. The Player (SR1535, under the Q4 conditions)
- `Opened::from_source`: a Matroska head opens `open_indexed_at` + `cueless_lazy` (SR1528's probe line); MP4 stays paged.
- Gate in `Player::tick` (named tail block, media/mod.rs): before `road_tick`, `walked(now, now + HORIZON + 1 Cluster)`;
  Whole -> play as today. NotYet -> `waiting()` true (the bus fires `MediaWaiting { waiting: true }`, the one word,
  SR1457), the clock and device held exactly as the live stall holds them, `walk(target, WALK_LOADS)` this tick
  (WALK_LOADS = 4: about 100x real time at 8 Mb/s, 27 calls a Cluster), vpts extended from the record; when Whole the
  road is rebuilt from the position (LONGPLAY-SEEK's new road) and `waiting: false`. Normal play walks ahead every tick
  (4 Clusters per tick against 1 per second played): it never waits after the first Cluster.
- A seek past the prefix = the same gate (target = the seek's): MediaWaiting while it walks; cancelled by a newer seek
  (the target is replaced) and by close (the walker drops). Ordinals: the record's pictures = the whole walk's.
- If ordinals cannot be held exact or a golden moves: STOP, the Player stays on open_at (Q4).

## 4. The editor and export (SR1536)
- `Media::open_reel`: `cueless_lazy` ON (a 2-hour 8 Mb/s cue-less reel adds in 2 calls, not 180,001 / 5.9 GB).
- Walk on lay, bounded per tick: `Sources::walk_tick(&Timeline, loads) -> Walking` (&self: each lazy reel's walker is a
  `Mutex<Demuxer>` in `Media`) walks each lazy reel toward its furthest laid clip end, `loads` in all per call; the face's
  `tick` calls it once (one line folded onto the existing tick line, LINE-NEUTRAL; nle_face.rs is over the cap already
  and gains no line). What the user sees: while a reel under the playhead is not walked, the preview holds its last still
  and the band says `waiting` (MediaWaiting's word), as the Player does; nothing new to read.
- Export WALKS FIRST (in its thread, before frame 0; Esc cancels it as any export): an export is a batch the person
  started and must be exact over its whole range; today that walk is paid at add, so walking first keeps every export
  that works today working at the same total cost, where refusing would turn a working export into a refusal plus a
  wait and a retry. The walk counts in the job's progress as `waiting`.

## 5. Closed tests (the whole walk `open_at` is the oracle; goldens never regenerated)
- demux_core tests/spans_walk.rs, the 8 NOCUES fixtures: NotYet at open for (0, dur); `walk(dur, 1)` adds one Cluster
  per call (reads per call pinned); once Whole, `walked_times` == the walk's video pts and `walked_keys` == its keyframes;
  walks interleaved with seeks and plays on the same open; the 2 h 8 Mb/s film's record held bytes pinned (about 1.7 MB).
- stria (SR1528's probe made a test): the 2 s cue-less pattern+pcm via `from_source`: picture times over the source
  NotYet (noted, not 10) before the walk, then 50 == the whole walk's 50 after.
- Player (Q4): seek to the end of a cue-less film: `waiting()` while walking, reads per tick <= pinned, MediaWaiting both
  edges once each, then the shown picture's ordinal and pts == a whole-walk open's; a newer seek cancels; close drops it.
  playerface.txt (1000) and playerface_live (217) EQUAL, untouched.
- Editor: a cue-less reel added lazily, laid, walked by ticks: schedule, render and exported bytes == the whole-walk
  reel's (media_at's equality); export from an unwalked reel walks first, same bytes.
- Go-reds (each alone, reverted, sha256): `walked` always Whole (the NotYet asserts red); the walk recording only its
  first Cluster (10 vs 50 red); `loads` ignored (the per-call pin red); the Player's gate removed (ordinal red); export
  not walking first (bytes / not-yet red).

## 6. Commit order
1. SR1533 (test only). 2. SR1534 demux_core walk.rs + spans_walk.rs. 3. SR1535 Player (media_open, media/ tail block,
the index arms in nle/road.rs + mod.rs). 4. SR1536 editor + export (open_reel, walk_tick, export start). 5. SR1537 note
+ SR1538 docs. Ledger row, evidence, gates in each.

## 7. The kernel must mirror (named only; kernel untouched)
vplay.rs and player.rs open over bytes (a memory open: the whole walk, unchanged). When they open a source lazily:
the Player's gate (walked / walk per tick / MediaWaiting), SetIndex over the record, and user-stria main.rs the same;
added to owed.md's TABLE-CALLERS-KERNEL.

## SR1537 PLAYER-OWED (short)
1. AUDIO-SWAP-NAME-ROAD: wrong today: `MediaInfo.audio_decoder` stays the open's name when the road's audio run swaps
   to the stand-in mid-stream (no pin reads it; no figure: a name, not a cost). Build: the run reports its swap through
   the same AtomicU8 the video run uses (`shown`), MediaInfo reads it. Proof: a container whose audio decoder refuses
   mid-stream, the info line says stand-in. Recommend: yes, small.
2. WAV unity pass-through: slower today: WAV sound 1.43x-1.46x of the old Player in release (0.08% -> 0.12% of a core),
   the f64 multiply-add `mix_into_f` 4.88 G of 76.64 G instructions (SR1504 callgrind). Build: one unity layer (one
   clip, 0 dB, centred, no fade, no resample) copies the source samples. Proof: byte-identical PCM, callgrind between two
   builds (the scripts' refusal kept). Recommend: NOT now: it passes the absolute rule by 4x; at most ~6% of the sound
   stage's instructions.
3. RENDER-SIZE-FROM-PICTURE: wrong today: a video track that states 0x0 and that a real decoder sizes from its bitstream
   is refused at open ("no video source to size the frame") where the old Player played it; no fixture in the tree.
   Build: the facts' size from the first decoded keyframe at open when the track states none. Proof: a Matroska with no
   PixelWidth/Height over a tree codec plays at its bitstream's size. Recommend: yes (a playable file refused).

## Questions for the measure
- Q1: the editor's "not yet" seen as the word `waiting` in the band (no MediaWaiting on the editor's bus): accepted?
- Q2: export walks first (above) rather than refusing.
- Q3: WALK_LOADS = 4 per tick for the Player, measured in the commit (reads per tick pinned), changed only by figure.

## The seat's verdict (verbatim, binding)

MEASURE: PASS — one record in the one core, exact or "not yet", never partial; faces decide when to walk. Conditions, binding:
1. The reorder margin "one Cluster" is a claim: prove it with a fixture whose pictures reorder ACROSS a Cluster boundary (a B-picture in Cluster n+1 with pts below Cluster n's last), or widen the rule to what the data shows (e.g. until a Cluster whose first picture is a keyframe with pts above every pts seen). A wrong ordinal from reorder is the failure this arc exists to prevent.
2. The cost of the prefix design, measured and stated in the evidence and for-peter words: a seek to the END of the 2-hour 8 Mb/s film: bytes read, seconds waiting on this box, against today's open (5.9 GB at open). During it the walk must answer a newer seek or close within one tick (pinned). If the wait is over about 10 s say so plainly; do not hide it behind "waiting".
3. NO line-neutral folding to dodge the file cap. nle_face.rs is over the cap: either the call goes in a small new module the face already ticks through, or you split nle_face.rs first as a pure move in its own commit (SR1507's method). Golfing a line to stay level is refused.
4. A Cluster that does not validate (index_trusted false): say what the user sees in the Player and the editor, by name, and test it: never a silent stop, never an endless waiting.
5. A read fault during a walk is shown where that file's other read faults go; waiting must end (fault named) rather than spin. Busy is asked again within BUSY_RETRIES.
6. Export walks first (Q2 yes): progress names what it is doing (not just "waiting"), and Esc during the walk leaves no partial file (the existing safe-write road proves it: test).
Q1 yes: the word `waiting` in the band, no new bus event. Q3 yes, WALK_LOADS measured and pinned with its figure.
SR1537: (1) AUDIO-SWAP-NAME-ROAD build. (3) RENDER-SIZE-FROM-PICTURE build, with the fixture made by the testkit (no fetched file), and a hostile size from the bitstream bounded as the existing decoders bound it. (2) WAV pass-through NOT built, owed with your figures. These are SR1537 and SR1538 after the editor commit.
Go.
