# PLAYERFACE stage 5 (SR1457): the live session on the road, and the old decode road deleted

Host only. A live (MSE) session now plays from the same `PlayerRoad` as a file, through LIVEGROW / LIVEPLAY (SR1480-SR1482,
merged at f06f436de). Live was the old pump's last user, so the Player's own decode road is deleted whole.

## The host's live source (nle.rs tail block)

- **`LiveSlot`:** the live source's current rebuilt demuxer (every buffered frame), its generation, each stream's buffered
  ranges (ns after its own first pts; a gap no wider than the frame's own duration, 1 ms at least, joins, as the MSE
  track buffer joins) and endOfStream.
- **The runs (`Vid`, the audio feed) continue in each refreshed demuxer:** at their cursor's end they re-share the newer
  generation and resume after their last delivered packet (`LiveRun`). With nothing newer they answer "not yet"; after
  endOfStream, the end.
- **LIVEPLAY's host contract** ("a growing source's audio AND video runs answer not yet at its buffered end, the
  minimum over its tracks"): `OwnedHost::buffered` answers the minimum end over the streams; `growth` says Growing until
  endOfStream, then Ended.
- **`PlayerRoad::refresh_live`:** rebuilds the source's media over the new demuxer, then grows the clip
  (`Renderer::grow`) while it was Growing.
- **No 1 µs slack:** a live source on the ns timeline lasts exactly its buffered length (`whole_ticks`' slack would put
  the clip end past the data, and the next append's first picture inside the stretch the walk had passed; measured: frame
  25 dropped). Files keep their pinned +1 µs. `Sources::into_live` lays the live one-clip timeline at that exact length.

## The Player (media.rs)

- `open_live` re-opens its road over the live parts; `refresh_live` keeps its signature (the bus and the tests call it)
  and its body is the road's refresh.
- `Live` keeps only `ended`, `waiting`, `sound_at_end` and `video_waits`: the delivered decode times and seek target are
  gone with the cursors they positioned.
- The stall (`live_stall`) holds the clock and the device (R2's underrun rule, through Waiting, C5):
  - once the last buffered picture is on glass (the old rule's moment, so the golden's holds are exact);
  - or the picture due waits (PLAYER-GAP-RULE: a gap between ranges STALLS);
  - or the sound has played to the buffered end.

  It releases when a refresh brings more.
- **Deleted, the old decode road:** `route`, the pump's packet loop and its bare-file read, `insert_frame`,
  `release_held`, `show`, `video_decoded`, `reseed_video`, `audio_swap_info`, the queue and its ordinals, `held`,
  `discard_before`, `eof`, `vdec`, `vswap`, the seek's decoder resets and bare reopen, `Scheduler::decide` (the
  scheduler keeps only its stats), `VIDEO_AHEAD` and `AUDIO_PREROLL_NS`, the `File` source's reader fields, and
  `queue_audio`'s channel map (the road's mix is already stereo).
- **ONE engine:** a session whose road the editor's engine refuses is refused at OPEN in the engine's words, never
  half-played (pinned: a 9-channel WAV → "no playable track: the player's engine refuses it: ... 9 channels ..."). No
  fixture in today's suites reached a fallback (probed over media, audio, spans_player, playerface and playerface_live
  before the deletion).

## The bus and Aether (C4: additive)

- **`SMessage::MediaWaiting { url, waiting }`** (libs/bandy): the bus fires it once at each change of
  `Player::waiting()`. KAT: `{"MediaWaiting":{"url":"u","waiting":true}}`.
- **Exhaustive matches over `SMessage`:** the only one that needed an arm is bandy's KAT completeness guard. Every other
  use has a wildcard; `cargo check --workspace --tests` was clean after the change. Aether's or-patterns (media/mod.rs
  `on_message`, main.rs's reply route) gained the variant, so it reaches the element.
- **Aether:** a playing element fires HTML's `waiting` once on `true` and `playing` once on `false`, through the same
  owed-`playing` flag its MSE readiness model keeps, so never twice. A paused element fires neither.

## Gates

- **The live golden** (recorded from the OLD Player at f06f436de, fd364c0cf; C1): **equal, 217 lines** (the holds' clocks
  exact).
- **The file golden** (re-recorded at SR1497 from the old Player): **equal, 1000 lines**.
- **PLAYER-GAP-RULE pin** (`playerface_live_a_gap_stalls_until_it_is_filled`): a 1 s hole holds the clock within a
  refresh of 1.0 s, the frame held; the fill resumes it; frames 0-74 once, in order.
- **Bus pin** (`playerface_live_the_bus_says_waiting_then_playing`): "waiting true", "waiting false", "ended".
- **Aether pin** (`stria_media_waiting_fires_waiting_then_playing_once`).
- **The one-engine pin** (`playerface_a_file_the_engine_refuses_is_refused_at_open_by_name`).
- **Unchanged and green:** media.rs 55, audio.rs 7, spans_player 11, longplay 4, playerface, bandy's KATs 243, aether's
  media2.

## Owed, named

- **AUDIO-SWAP-NAME-ROAD:** `MediaInfo.audio_decoder` no longer changes to "stand-in" when a container's audio decoder
  swaps mid-stream (the swap is the road's run's; no pin read it).
- **RENDER-SIZE-FROM-PICTURE** (from SR1454): now an open-time refusal by name rather than a fallback.

## The budget (C2): NOT met; see budget-correction.md

The earlier alternated budgets (SR1454-SR1456 and this stage's first live run) were invalid: both sides built the
worktree. Measured right (each tree built from itself, cumulative against 1e535c03d):
- the live video is under budget (0.96x / 0.98x);
- live with sound is +8% in release;
- the cut's pictures (dev) and the sound of a cheap decoder (WAV) are over. The seek is well under.

The coordinator rules before SR1458.

## Go-reds (each red, then restored) and the suites

- The stall ignoring the road's Waiting → `playerface_live_a_gap_stalls_until_it_is_filled` red.
- The bus not firing `MediaWaiting` → `playerface_live_the_bus_says_waiting_then_playing` red.
- `cargo test -p timeline_core -p export_core -p stria -p nle -p bandy --no-fail-fast` (offline): rc 101, the known
  container-font red only (striaentryusage_bare_word_refused_with_usage); 51 binaries green.
- aether `media2` and `media_element`: green.
