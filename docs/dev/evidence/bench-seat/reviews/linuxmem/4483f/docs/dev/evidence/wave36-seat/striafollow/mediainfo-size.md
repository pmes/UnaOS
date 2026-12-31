# MEDIAINFO-SIZE-FROM-PICTURE (LEDGER SR1547): MediaInfo shows the size a sizeless track plays at

MEASURE: PASS — a wrong figure: MediaInfo showed 0x0 for a file the Player now sizes from its first picture (SR1538); it
shows the decoded size. (No design round, the brief's line.)

## As built (handlers/stria)

- nle/engine.rs, SR1538's named tail block: `Sources::picture_size(id)` (crate-visible): the reel's `Media::picture_size`,
  the ONE first-picture size the renderer's facts take (a real decoder only, bounded by `picture_side_bound`, kept once
  found in the reel's `OnceLock`, so the open's ask is the play's answer and is not decoded twice).
- media/mod.rs `Player::open`: one line after the track's stated size: a track stating 0 x 0 takes that size from the
  open's own road (`host`, the Player's Sources); a stated size is kept; no real decoder or no picture keeps 0 x 0. The
  open line (`open_line`) and every reader of `Player::info()` (the info panel) show it.

## Test (tests/render_size.rs, SR1538's fixture: a Matroska H.264 track stating 0 x 0, the pattern at 160 x 120)

`mediainfo_shows_the_decoded_size_of_a_track_that_states_none`: `info()` is 160 x 120, real video. Go-red: the line
disabled (the stated size only): `(0, 0)` against `(160, 120)`, red; restored sha256-identical
(logs/sr1547-gored-stated-only.txt).

Runs: render_size 3, media 55, playerface 10, nocues_player 6 (logs/sr1547-*.txt).

Not done: a cue-less reel whose first pictures are not walked at open answers no picture there, and MediaInfo keeps the
stated 0 x 0 (the facts' own rule: a miss is asked again; MediaInfo is made once at open).

Rows: BP-handlers-6 kept (the Player reads the one open), BP-handlers-4 / BP-shape-2 kept (no core touched).
